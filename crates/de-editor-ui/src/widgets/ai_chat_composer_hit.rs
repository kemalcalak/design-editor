//! Hit-testing, hover, cursor and tooltips of the composer (#402), over
//! the boxes [`ComposerLayout`](super::ai_chat_composer::ComposerLayout)
//! resolves for paint.

use super::ai_chat_composer::{ComposerBar, ComposerLayout, TABS};
use super::ai_chat_hit::AIChatHit;
use super::ai_chat_panel::{AIChatPlaceholder, FooterLayout};
use super::ai_chat_panel_controls::attachment_row_hit;
use super::chrome_density::metrics;
use super::chrome_tooltip::TOOLTIP_DWELL_MS;
use super::label_widths::LabelWidths;
use super::tooltip::{paint_tooltip, TooltipPlacement};
use super::PaintCx;
use crate::{Point2D, Rect};
use de_editor_core::{ChatFooterButton, ChatHeaderButton, EditorUiState};

/// The pointer shape the composer asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposerCursor {
    /// Over the draft.
    Text,
    /// Over something to press.
    Pointer,
}

/// The composer control a tooltip hangs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ComposerControl {
    Tab(ChatHeaderButton),
    Footer(ChatFooterButton),
}

impl AIChatPlaceholder<'_> {
    /// The controls the shared menus and pickers anchor to. The context
    /// panel opens from its row in the "+" menu, so it hangs on that.
    pub(crate) fn composer_footer(&self, layout: &ComposerLayout) -> FooterLayout {
        // As tall as the pill's row, so what opens there clears its edge.
        let _density = self.density_scope();
        let row_h = metrics().composer_bar_height;
        let plus = Rect::xywh(
            layout.plus.origin.x,
            layout.plus.origin.y - (row_h - layout.plus.size.y) / 2.0,
            layout.plus.size.x,
            row_h,
        );
        FooterLayout {
            plus,
            mention: None,
            model: layout.model,
            stop: match layout.bar {
                Some(ComposerBar::Run { stop, .. }) => stop,
                _ => Rect::ZERO,
            },
            send: layout.send,
        }
    }

    pub(crate) fn style_clear(&self, layout: &ComposerLayout) -> Option<Rect> {
        let clearable = self.style_receipt.as_ref()?.clearable;
        layout
            .style
            .filter(|_| clearable)
            .map(super::ai_chat_composer::chip_clear)
    }

    /// What a press at `point` does, menus and pickers aside. `None` off
    /// the composer, the canvas beside its bar included.
    pub(crate) fn composer_hit(&self, rect: Rect, point: Point2D) -> Option<AIChatHit> {
        let layout = self.composer_layout(rect);
        if !layout.contains(point) {
            return None;
        }
        // An open picker is modal: any press on the composer closes it.
        if self.model_picker.open {
            return Some(AIChatHit::ToggleModelPicker);
        }
        let on = |rect: Rect| rect.contains(point);
        if let Some(band) = layout.band.filter(|band| on(*band)) {
            let Some(view) = self.permission.as_ref() else {
                return Some(AIChatHit::OpenMcpSettings);
            };
            return Some(
                super::ai_chat_permission_prompt::permission_hit(band, view, point)
                    .map_or(AIChatHit::Inside, AIChatHit::AnswerPermission),
            );
        }
        match layout.bar {
            Some(ComposerBar::Tabs { rect, items, .. }) if on(rect) => {
                let tab = items.iter().position(|item| on(*item)).map(|i| TABS[i]);
                return Some(match tab {
                    Some(ChatHeaderButton::NewChat) => AIChatHit::NewChat,
                    Some(ChatHeaderButton::SessionMenu) => AIChatHit::ToggleSessionMenu,
                    Some(_) => AIChatHit::ToggleMaximize,
                    // Between the buttons: keep the draft's focus.
                    None => AIChatHit::FocusInput,
                });
            }
            Some(ComposerBar::Run { rect, stop }) if on(rect) => {
                return Some(if on(stop) {
                    AIChatHit::Stop
                } else {
                    // The rest of the bar opens the chat the step is in.
                    AIChatHit::ToggleMaximize
                });
            }
            Some(ComposerBar::Reply { rect, dismiss, .. }) if on(rect) => {
                return Some(if on(dismiss) {
                    AIChatHit::DismissReply
                } else {
                    AIChatHit::ToggleMaximize
                });
            }
            _ => {}
        }
        let working = self.is_streaming();
        // Only the text itself takes a press while a turn runs: a send gives
        // up focus, and this is the way back to writing the next request.
        // A draft being written keeps the keyboard: without it the next
        // letters would pick tools.
        let idle = if working && !on(layout.field) && !self.state.focused {
            AIChatHit::Inside
        } else {
            AIChatHit::FocusInput
        };
        if on(layout.plus) {
            return Some(AIChatHit::TogglePlusMenu);
        }
        if on(layout.model) {
            return Some(if !self.usable_agent {
                AIChatHit::OpenProviderSettings
            } else if self.state.available_models.is_empty() {
                idle
            } else {
                AIChatHit::ToggleModelPicker
            });
        }
        if on(layout.send) {
            return Some(if self.composer_can_send() {
                AIChatHit::Send
            } else {
                idle
            });
        }
        if self.style_clear(&layout).is_some_and(on) {
            return Some(AIChatHit::ClearPinnedStyle);
        }
        let clear = layout.selection.and_then(|chip| chip.clear);
        if clear.is_some_and(on) {
            return Some(AIChatHit::ClearSelection);
        }
        if let Some(row) = layout.attachments.filter(|row| on(*row)) {
            let staged = self.state.pending_attachments.len();
            return Some(attachment_row_hit(row, point, staged).unwrap_or(idle));
        }
        if on(layout.field) && !self.state.input.text().is_empty() {
            let mut widths = LabelWidths::cached();
            let text = self.composer_text(&layout, &mut widths);
            return Some(AIChatHit::SelectInputText(
                text.offset_at(point, &mut widths),
            ));
        }
        Some(idle)
    }

    pub(crate) fn composer_footer_hover(
        &self,
        rect: Rect,
        point: Point2D,
    ) -> Option<ChatFooterButton> {
        let band = self.composer_layout(rect).band;
        if self.permission.is_some() && band.is_some_and(|band| band.contains(point)) {
            return Some(ChatFooterButton::Permission);
        }
        Some(match self.composer_hit(rect, point)? {
            AIChatHit::TogglePlusMenu => ChatFooterButton::PlusMenu,
            AIChatHit::OpenProviderSettings | AIChatHit::ToggleModelPicker => {
                ChatFooterButton::ModelPicker
            }
            AIChatHit::Stop => ChatFooterButton::Stop,
            _ if self.composer_layout(rect).send.contains(point) => ChatFooterButton::Send,
            _ => return None,
        })
    }

    /// The pointer over the composer, or `None` off it, under one of its
    /// menus, or where a press only keeps the focus.
    pub fn composer_cursor_at(&self, rect: Rect, point: Point2D) -> Option<ComposerCursor> {
        if !self.composer_only || self.open_menu_hit(rect, point).is_some() {
            return None;
        }
        match self.composer_hit(rect, point)? {
            AIChatHit::Inside => None,
            AIChatHit::SelectInputText(_) => Some(ComposerCursor::Text),
            AIChatHit::FocusInput => self
                .composer_layout(rect)
                .field
                .contains(point)
                .then_some(ComposerCursor::Text),
            _ => Some(ComposerCursor::Pointer),
        }
    }

    fn tooltip_shows(&self) -> bool {
        let menu_open = self.plus_menu_open
            || self.session_menu_open
            || self.model_picker.open
            || self.parallel_agents_picker_open
            || self.context_rows.is_some();
        self.button_tooltip_due && !menu_open
    }

    /// The whole call of the prompt in `band` a pointer rests on, above it
    /// and not past `ceiling`.
    pub(crate) fn paint_permission_card(&self, cx: &mut PaintCx<'_>, band: Rect, ceiling: f32) {
        let resting = self.footer_hover == Some(ChatFooterButton::Permission);
        if let Some(view) = self.permission.as_ref().filter(|_| resting) {
            if self.tooltip_shows() {
                super::ai_chat_permission_prompt::paint_permission_details(
                    cx, band, ceiling, self.theme, view.full,
                );
            }
        }
    }

    /// Name the docked chat's button under a resting pointer: its glyph
    /// buttons, and the model with the provider its button leaves out.
    pub(crate) fn paint_panel_tooltip(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        if let Some(band) = self.mcp_notice_row(rect) {
            self.paint_permission_card(cx, band, rect.origin.y);
        }
        let Some(control) = hovered(self.header_hover, self.footer_hover) else {
            return;
        };
        if !self.tooltip_shows() {
            return;
        }
        let (anchor, label) = match control {
            ComposerControl::Tab(ChatHeaderButton::SessionMenu) => {
                (self.header(rect).history, self.t("composer.earlier"))
            }
            ComposerControl::Tab(ChatHeaderButton::NewChat) => {
                (self.header(rect).new_chat, self.t("ai.newChat"))
            }
            ComposerControl::Tab(_) => return,
            ComposerControl::Footer(button) => {
                let footer = self.footer_layout(rect);
                match button {
                    ChatFooterButton::PlusMenu => (footer.plus, self.t("chat.plus.attach")),
                    ChatFooterButton::Mention => match footer.mention {
                        Some(mention) => (mention, self.t("chat.mention.insert")),
                        None => return,
                    },
                    ChatFooterButton::Send => (footer.send, self.t("ai.sendMessage")),
                    ChatFooterButton::ModelPicker if self.usable_agent => {
                        (footer.model, self.model_chip_label.as_str())
                    }
                    _ => return,
                }
            }
        };
        let placement = match control {
            ComposerControl::Tab(_) => TooltipPlacement::Below,
            ComposerControl::Footer(_) => TooltipPlacement::Above,
        };
        let clamp = (rect.origin.x, rect.origin.x + rect.size.x);
        paint_tooltip(cx, &self.theme, anchor, label, None, placement, Some(clamp));
    }

    /// The control whose tooltip is due and its label: only controls that
    /// do not read their name on the pill, and the model, whose provider
    /// the pill leaves out.
    pub(crate) fn composer_tooltip(&self, layout: &ComposerLayout) -> Option<(Rect, &str)> {
        if !self.tooltip_shows() {
            return None;
        }
        match hovered(self.header_hover, self.footer_hover)? {
            ComposerControl::Tab(tab) => {
                let anchor = match layout.bar? {
                    ComposerBar::Tabs {
                        items,
                        labelled: false,
                        ..
                    } => items[TABS.iter().position(|t| *t == tab)?],
                    ComposerBar::Reply { dismiss, .. } if tab == ChatHeaderButton::DismissReply => {
                        dismiss
                    }
                    ComposerBar::Reply {
                        open,
                        labelled: false,
                        ..
                    } => open,
                    _ => return None,
                };
                Some((anchor, self.composer_tab_label(tab)))
            }
            ComposerControl::Footer(ChatFooterButton::PlusMenu) => {
                Some((layout.plus, self.t("chat.plus.attach")))
            }
            ComposerControl::Footer(ChatFooterButton::Send) => {
                Some((layout.send, self.t("ai.sendMessage")))
            }
            ComposerControl::Footer(ChatFooterButton::ModelPicker) if self.usable_agent => {
                Some((layout.model, self.model_chip_label.as_str()))
            }
            ComposerControl::Footer(ChatFooterButton::ModelPicker) if !layout.model_labelled => {
                Some((layout.model, self.label_no_models.as_str()))
            }
            ComposerControl::Footer(_) => None,
        }
    }
}

fn hovered(
    header: Option<ChatHeaderButton>,
    footer: Option<ChatFooterButton>,
) -> Option<ComposerControl> {
    header
        .map(ComposerControl::Tab)
        .or(footer.map(ComposerControl::Footer))
}

/// When the resting pointer earns a tooltip, or `None` when it rests on no
/// button of the composer or the docked chat.
fn due_ms(ui: &EditorUiState) -> Option<u64> {
    hovered(ui.chat_header_hover, ui.chat_footer_hover)?;
    if !ui.chat_composer_only() && !ui.chat_pinned() {
        return None;
    }
    Some(
        ui.chat_button_hover_since_ms?
            .saturating_add(TOOLTIP_DWELL_MS),
    )
}

pub(crate) fn tooltip_due(ui: &EditorUiState, now_ms: u64) -> bool {
    due_ms(ui).is_some_and(|due| now_ms >= due)
}

/// The one wake a pending tooltip needs. `None` once it shows.
pub(crate) fn next_deadline_ms(ui: &EditorUiState, now_ms: u64) -> Option<u64> {
    due_ms(ui).filter(|due| now_ms < *due)
}
