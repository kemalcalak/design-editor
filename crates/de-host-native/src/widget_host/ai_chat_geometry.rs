//! AI chat floating-panel geometry.

use super::helpers::{AICHAT_INSET_BOTTOM, AICHAT_INSET_LEFT};
use super::WidgetHostNative;
use de_editor_core::ChatAnchor;
use de_editor_ui::widgets::label_widths::LabelWidths;
use de_editor_ui::widgets::{
    AIChatPlaceholder, AI_CHAT_MINIMIZED_HEIGHT, AI_CHAT_MIN_HEIGHT, AI_CHAT_MIN_WIDTH,
};
use de_editor_ui::{Point2D, Rect};

impl WidgetHostNative {
    /// Whether the window point `(x, y)` lies on the chat panel as last
    /// laid out — where a dropped file becomes a chat attachment (#398)
    /// instead of a canvas import.
    pub fn chat_panel_contains(&self, x: f32, y: f32) -> bool {
        self.chat_covers(
            Point2D::new(x, y),
            self.last_viewport_w,
            self.last_viewport_h,
        )
    }

    /// Whether the chat paints something at `point`. The composer's rect is
    /// the box around its pill and the narrower bar above, so the rect
    /// alone would also claim the canvas beside the bar.
    pub(in crate::widget_host) fn chat_covers(
        &self,
        point: Point2D,
        viewport_w: f32,
        viewport_h: f32,
    ) -> bool {
        self.ai_chat_rect(viewport_w, viewport_h)
            .is_some_and(|rect| {
                AIChatPlaceholder::from_editor(&self.editor_state).surface_contains(rect, point)
            })
    }

    /// Whether the wheel at `point` belongs to the composer over the canvas
    /// and its open menus, so it never zooms or pans what is behind them.
    pub(in crate::widget_host) fn chat_keeps_wheel(
        &self,
        point: Point2D,
        viewport_w: f32,
        viewport_h: f32,
    ) -> bool {
        if !self.editor_state.editor_ui.chat_composer_only() {
            return false;
        }
        self.ai_chat_rect(viewport_w, viewport_h)
            .is_some_and(|rect| {
                let panel = AIChatPlaceholder::from_editor(&self.editor_state);
                panel.surface_contains(rect, point) || panel.menu_contains(rect, point)
            })
    }

    /// The panel's width in BOTH states — minimizing changes the height
    /// only, so the bar and the panel must read this one function or their
    /// edges drift apart as soon as the user resizes.
    pub(in crate::widget_host) fn ai_chat_panel_width(&self) -> f32 {
        self.editor_state.chat.panel_width.max(AI_CHAT_MIN_WIDTH)
    }

    pub(in crate::widget_host) fn ai_chat_size(&self) -> (f32, f32) {
        let height = if self.editor_state.chat.is_minimized() {
            AI_CHAT_MINIMIZED_HEIGHT
        } else {
            self.editor_state.chat.panel_height.max(AI_CHAT_MIN_HEIGHT)
        };
        (self.ai_chat_panel_width(), height)
    }

    pub(in crate::widget_host) fn ai_chat_rect(
        &self,
        viewport_w: f32,
        viewport_h: f32,
    ) -> Option<Rect> {
        // The chat is PINNED into a left column — the workspace's dock,
        // or the professional editor's Chat tab — whenever one owns it:
        // the panel stops being floating/minimized/draggable and fills
        // the column. A pinned-but-closed column (panel shut, another
        // tab showing, presenting) means no chat at all, never a
        // floating fallback. Both columns resolve through the ONE
        // shared helper so they cannot drift apart again.
        use de_editor_ui::widgets::host_canvas_geometry::{pinned_chat, PinnedChat};
        match pinned_chat(&self.editor_state, viewport_w, viewport_h) {
            Some(PinnedChat::At(rect)) => return Some(rect),
            Some(PinnedChat::Closed) => return None,
            Some(PinnedChat::Composer { x, bottom, width }) => {
                // Composer-only: the height follows the draft, the bar and
                // the band above it, so the widget resolves it and grows
                // UPWARD from the canvas floor. Whether a draft still fits
                // on the pill's line depends on real widths, and this runs
                // before paint has measured the newest character.
                let panel = AIChatPlaceholder::from_editor_at(&self.editor_state, self.now_ms);
                let height = if self.editor_state.chat.input.text().is_empty()
                    && self.editor_state.chat.input.composition().is_none()
                {
                    panel.composer_only_height(width)
                } else {
                    self.with_measure_only(|backend| {
                        panel.composer_only_height_with(width, &mut LabelWidths::measuring(backend))
                    })
                };
                return Some(Rect {
                    origin: Point2D::new(x, bottom - height),
                    size: Point2D::new(width, height),
                });
            }
            None => {}
        }
        let (cx0, cy0, cw, ch) = self.canvas_region(viewport_w, viewport_h);
        if self.editor_state.chat.is_minimized() {
            return de_editor_ui::widgets::host_canvas_geometry::minimized_chat_bar_rect(
                self.editor_state.chat.anchor,
                self.ai_chat_panel_width(),
                self.editor_state.chat.panel_position,
                cx0,
                cy0,
                cw,
                ch,
            );
        }
        let (panel_w, panel_h) = self.ai_chat_size();
        if self.editor_state.chat.maximized {
            let inset = 12.0;
            if cw <= inset * 2.0 + 16.0 || ch <= inset * 2.0 + 16.0 {
                return None;
            }
            return Some(Rect {
                origin: Point2D::new(cx0 + inset, cy0 + inset),
                size: Point2D::new(cw - inset * 2.0, ch - inset * 2.0),
            });
        }
        if cw <= panel_w + AICHAT_INSET_LEFT + 16.0 || ch <= panel_h + 16.0 {
            return None;
        }
        if let Some(d) = self.chat_drag {
            return Some(Rect {
                origin: Point2D::new(d.pos_x, d.pos_y),
                size: Point2D::new(panel_w, panel_h),
            });
        }
        if let Some((x, y)) = self.editor_state.chat.panel_position {
            return Some(Rect {
                origin: Point2D::new(x, y),
                size: Point2D::new(panel_w, panel_h),
            });
        }
        let (x, y) = match self.editor_state.chat.anchor {
            ChatAnchor::TopLeft => (cx0 + AICHAT_INSET_LEFT, cy0 + AICHAT_INSET_BOTTOM),
            ChatAnchor::TopRight => (
                cx0 + cw - panel_w - AICHAT_INSET_BOTTOM,
                cy0 + AICHAT_INSET_BOTTOM,
            ),
            ChatAnchor::BottomLeft => (
                cx0 + AICHAT_INSET_LEFT,
                cy0 + ch - panel_h - AICHAT_INSET_BOTTOM,
            ),
            ChatAnchor::BottomRight => (
                cx0 + cw - panel_w - AICHAT_INSET_BOTTOM,
                cy0 + ch - panel_h - AICHAT_INSET_BOTTOM,
            ),
        };
        Some(Rect {
            origin: Point2D::new(x, y),
            size: Point2D::new(panel_w, panel_h),
        })
    }
}
