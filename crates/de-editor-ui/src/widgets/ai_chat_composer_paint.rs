//! Paint of the composer over the canvas (#402), over the boxes
//! [`ComposerLayout`] resolves.

use super::ai_chat_chrome::{chat_label, label_baseline};
use super::ai_chat_composer::{
    ComposerBar, ComposerLayout, SelectionChip, BAR_ICON, BAR_ICON_GAP, BAR_ITEM_PAD, CHEVRON,
    CHIP_CLEAR, CHIP_GAP, CHIP_ICON, CHIP_PAD, GAP, LABEL_WEIGHT, MODEL_GAP, MODEL_PAD, STOP_ICON,
    STYLE_SWATCHES, SWATCH, SWATCH_GAP, TABS,
};
use super::ai_chat_composer_run::RunStatus;
use super::ai_chat_panel::AIChatPlaceholder;
use super::chrome_density::metrics;
use super::icons::{draw_icon, Icon};
use super::label_widths::LabelWidths;
use super::text_metrics::CHROME_FONT_FAMILY;
use super::tooltip::{self, TooltipPlacement};
use super::PaintCx;
use crate::{Color, Point2D, Rect};
use de_editor_core::chat_reply_notice::ReplyNoticeKind;
use de_editor_core::{ChatFooterButton, ChatHeaderButton};

/// Glyph stroke, thin as in the design: the row is dense with them.
const STROKE: f32 = 1.3;
const PLUS_GLYPH: f32 = 16.0;
const SEND_GLYPH: f32 = 15.0;
const RUN_DOT: f32 = 8.0;
const REPLY_ICON: f32 = 14.0;
const RUN_PAD: f32 = 12.0;
const RUN_GAP: f32 = 8.0;
/// Least room a step's detail is still worth painting in.
const RUN_DETAIL_MIN_W: f32 = 40.0;
const BAR_RADIUS: f32 = 10.0;

/// `rect` with a `size` glyph centred in it.
fn centred_glyph(cx: &mut PaintCx<'_>, icon: Icon, rect: Rect, size: f32, ink: Color) {
    let at = Point2D::new(
        rect.origin.x + (rect.size.x - size) / 2.0,
        rect.origin.y + (rect.size.y - size) / 2.0,
    );
    draw_icon(cx.backend, icon, at, size, ink, STROKE);
}

/// `text` in the composer's label face, cut to `max_w`. Returns its width.
fn label(
    cx: &mut PaintCx<'_>,
    text: &str,
    weight: u16,
    ink: Color,
    x: f32,
    max_w: f32,
    row: Rect,
) -> f32 {
    let size = metrics().composer_label_size;
    let mut widths = LabelWidths::measuring(&mut *cx.backend);
    let fitted = widths.fit(text, max_w.max(0.0), size, CHROME_FONT_FAMILY, weight);
    let width = widths.chrome_weighted(&fitted, size, weight);
    let baseline = label_baseline(row, size);
    chat_label(cx, &fitted, size, ink, weight, Point2D::new(x, baseline));
    width
}

impl AIChatPlaceholder<'_> {
    pub(crate) fn paint_composer(&self, cx: &mut PaintCx<'_>, rect: Rect, layout: &ComposerLayout) {
        let _density = self.density_scope();
        let p = &self.palette;
        if let Some(band) = layout.band {
            self.paint_card(cx, band, 6.0, p.border);
            if let Some(view) = self.permission.as_ref() {
                super::ai_chat_permission_prompt::paint_permission_prompt(
                    cx, band, self.theme, view,
                );
            } else if let Some(notice) = self.mcp_notice.as_deref() {
                super::ai_chat_mcp_notice::paint_mcp_notice(cx, band, self.theme, notice);
            }
        }
        match (layout.bar, self.run()) {
            (Some(ComposerBar::Run { rect, stop }), Some(status)) => {
                self.paint_run_bar(cx, rect, stop, status);
            }
            (
                Some(ComposerBar::Tabs {
                    rect,
                    items,
                    labelled,
                }),
                _,
            ) => {
                self.paint_tabs(cx, rect, items, labelled);
            }
            (
                Some(ComposerBar::Reply {
                    rect,
                    open,
                    labelled,
                    dismiss,
                }),
                _,
            ) => self.paint_reply(cx, rect, open, labelled, dismiss),
            _ => {}
        }
        let edge = if self.state.focused {
            p.accent
        } else {
            p.border
        };
        self.paint_card(cx, layout.card, metrics().composer_bar_height / 2.0, edge);
        if let Some(row) = layout.attachments {
            super::ai_chat_panel_controls::paint_attachment_row(cx, &self.theme, row, self.state);
        }
        self.paint_controls(cx, layout);

        let (text, placeholder) = {
            let mut widths = LabelWidths::measuring(&mut *cx.backend);
            (
                self.composer_text(layout, &mut widths),
                self.composer_placeholder(layout.field.size.x, &mut widths),
            )
        };
        text.paint(cx, p, self.state, placeholder, self.now_ms);

        if let Some(band) = layout.band {
            self.paint_permission_card(cx, band, 0.0);
        }
        if let Some((anchor, label)) = self.composer_tooltip(layout) {
            // The window's far edge is unknown here; the composer never
            // reaches it, so its own rect bounds the bubble.
            let clamp = (rect.origin.x, rect.origin.x + rect.size.x);
            tooltip::paint_tooltip(
                cx,
                &self.theme,
                anchor,
                label,
                None,
                TooltipPlacement::Above,
                Some(clamp),
            );
        }
    }

    /// A floating card in the shape of its height, with the soft shadow of
    /// the chat's other popovers.
    fn paint_card(&self, cx: &mut PaintCx<'_>, rect: Rect, radius: f32, edge: Color) {
        let p = &self.palette;
        let radius = radius.min(rect.size.y / 2.0);
        let shadow = Rect::xywh(rect.origin.x, rect.origin.y + 3.0, rect.size.x, rect.size.y);
        cx.backend
            .fill_round_rect(shadow, radius, super::home_surface::fade(p.shadow, 0.4));
        cx.backend.fill_round_rect(rect, radius, p.surface);
        cx.backend.stroke_round_rect(rect, radius, edge, 1.0);
    }

    fn footer_active(&self, button: ChatFooterButton) -> bool {
        self.footer_hover == Some(button) || self.footer_pressed == Some(button)
    }

    fn paint_controls(&self, cx: &mut PaintCx<'_>, layout: &ComposerLayout) {
        let p = &self.palette;
        let round = layout.plus.size.y / 2.0;
        if self.plus_menu_open
            || self.context_rows.is_some()
            || self.footer_active(ChatFooterButton::PlusMenu)
        {
            cx.backend.fill_round_rect(layout.plus, round, p.subtle);
        }
        centred_glyph(cx, Icon::Plus, layout.plus, PLUS_GLYPH, p.text_2);
        // Mentions and files are staged: the "+" menu lists them.
        if self.staged_context > 0 {
            let d = 6.0;
            cx.backend.fill_round_rect(
                Rect::xywh(
                    layout.plus.origin.x + layout.plus.size.x - d - 5.0,
                    layout.plus.origin.y + 5.0,
                    d,
                    d,
                ),
                d / 2.0,
                p.accent,
            );
        }
        if let Some(chip) = layout.style {
            self.paint_style(cx, layout, chip);
        }
        if let Some(chip) = layout.selection {
            self.paint_selection(cx, chip);
        }
        self.paint_model(cx, layout);
        self.paint_send(cx, layout.send);
    }

    fn paint_style(&self, cx: &mut PaintCx<'_>, layout: &ComposerLayout, chip: Rect) {
        let (p, Some(receipt)) = (&self.palette, self.style_receipt.as_ref()) else {
            return;
        };
        cx.backend
            .fill_round_rect(chip, chip.size.y / 2.0, p.subtle);
        let mut x = chip.origin.x + CHIP_PAD;
        if receipt.swatches.is_empty() {
            let clear = if receipt.clearable {
                CHIP_GAP + CHIP_CLEAR
            } else {
                0.0
            };
            let room = chip.origin.x + chip.size.x - CHIP_PAD - clear - x;
            label(cx, &receipt.name, LABEL_WEIGHT, p.text_2, x, room, chip);
        }
        for swatch in receipt.swatches.iter().take(STYLE_SWATCHES) {
            let box_ = Rect::xywh(
                x,
                chip.origin.y + (chip.size.y - SWATCH) / 2.0,
                SWATCH,
                SWATCH,
            );
            cx.backend.fill_round_rect(box_, 2.5, *swatch);
            // Light and dark ends of a palette vanish into the chip.
            cx.backend.stroke_round_rect(box_, 2.5, p.border, 1.0);
            x += SWATCH + SWATCH_GAP;
        }
        if self.style_clear(layout).is_some() {
            chip_cross(cx, chip, p.text_2);
        }
    }

    pub(crate) fn paint_selection(&self, cx: &mut PaintCx<'_>, chip: SelectionChip) {
        let p = &self.palette;
        let (ink, fill, icon) = if self.selected_component {
            (p.component, p.component_wash, Icon::Component)
        } else {
            (p.selection, p.selection_wash, Icon::SelectionPointer)
        };
        let rect = chip.rect;
        cx.backend.fill_round_rect(rect, rect.size.y / 2.0, fill);
        let x = rect.origin.x + CHIP_PAD;
        let y = rect.origin.y + (rect.size.y - CHIP_ICON) / 2.0;
        draw_icon(cx.backend, icon, Point2D::new(x, y), CHIP_ICON, ink, STROKE);
        let mut right = rect.origin.x + rect.size.x - CHIP_PAD;
        if chip.clear.is_some() {
            chip_cross(cx, rect, ink);
            right -= CHIP_CLEAR + CHIP_GAP;
        }
        if chip.labelled {
            let x = x + CHIP_ICON + CHIP_GAP;
            label(
                cx,
                &self.selection_chip_label(),
                LABEL_WEIGHT,
                ink,
                x,
                right - x,
                rect,
            );
        }
    }

    fn paint_model(&self, cx: &mut PaintCx<'_>, layout: &ComposerLayout) {
        let p = &self.palette;
        let rect = layout.model;
        let hovered = self.footer_active(ChatFooterButton::ModelPicker) || self.model_picker.open;
        if hovered {
            cx.backend.fill_round_rect(rect, 8.0, p.subtle);
        }
        let (text, ink, icon) = if self.usable_agent {
            (self.model_name.as_str(), p.text_2, Icon::ChevronDown)
        } else {
            (
                self.label_no_models.as_str(),
                p.accent_ink(),
                Icon::ArrowRight,
            )
        };
        let ink = if hovered { p.text } else { ink };
        let icon_x = rect.origin.x + rect.size.x - MODEL_PAD - CHEVRON;
        if layout.model_labelled {
            let x = rect.origin.x + MODEL_PAD;
            label(cx, text, LABEL_WEIGHT, ink, x, icon_x - MODEL_GAP - x, rect);
        }
        let at = Point2D::new(icon_x, rect.origin.y + (rect.size.y - CHEVRON) / 2.0);
        draw_icon(cx.backend, icon, at, CHEVRON, ink, STROKE);
    }

    fn paint_send(&self, cx: &mut PaintCx<'_>, circle: Rect) {
        let p = &self.palette;
        let (fill, ink) = if self.composer_can_send() {
            let alpha = if self.footer_pressed == Some(ChatFooterButton::Send) {
                0.8
            } else if self.footer_hover == Some(ChatFooterButton::Send) {
                0.9
            } else {
                1.0
            };
            (p.accent.with_alpha(alpha), p.on_accent)
        } else {
            (p.subtle, p.text_2)
        };
        cx.backend
            .fill_round_rect(circle, circle.size.y / 2.0, fill);
        centred_glyph(cx, Icon::ArrowUp, circle, SEND_GLYPH, ink);
    }

    /// The wash under a hovered bar button. Returns its ink.
    fn bar_button(&self, cx: &mut PaintCx<'_>, tab: ChatHeaderButton, rect: Rect) -> Color {
        let p = &self.palette;
        if self.header_hover == Some(tab) || self.header_pressed == Some(tab) {
            cx.backend.fill_round_rect(rect, 7.0, p.subtle);
            p.text
        } else {
            p.text_2
        }
    }

    /// How a turn nobody watched ended: an icon for answer, question or
    /// error, its line, and the way to the whole of it.
    fn paint_reply(
        &self,
        cx: &mut PaintCx<'_>,
        rect: Rect,
        open: Rect,
        labelled: bool,
        dismiss: Rect,
    ) {
        let p = &self.palette;
        let Some(reply) = self.reply_notice.as_ref() else {
            return;
        };
        self.paint_card(cx, rect, BAR_RADIUS + 1.0, p.border);
        let (icon, ink) = match reply.kind {
            ReplyNoticeKind::Answer => (Icon::CheckCircle, p.accent),
            ReplyNoticeKind::Question => (Icon::HelpCircle, p.accent),
            ReplyNoticeKind::Error => (Icon::AlertCircle, self.theme.destructive),
        };
        let x = rect.origin.x + RUN_PAD;
        let y = rect.origin.y + (rect.size.y - REPLY_ICON) / 2.0;
        draw_icon(
            cx.backend,
            icon,
            Point2D::new(x, y),
            REPLY_ICON,
            ink,
            STROKE,
        );
        let x = x + REPLY_ICON + RUN_GAP;
        let room = open.origin.x - RUN_GAP - x;
        label(cx, &reply.text, LABEL_WEIGHT, p.text, x, room, rect);

        let ink = self.bar_button(cx, ChatHeaderButton::ToggleMaximize, open);
        let x = open.origin.x + BAR_ITEM_PAD;
        let y = open.origin.y + (open.size.y - BAR_ICON) / 2.0;
        let at = Point2D::new(x, y);
        draw_icon(cx.backend, Icon::PanelLeft, at, BAR_ICON, ink, STROKE);
        if labelled {
            let x = x + BAR_ICON + BAR_ICON_GAP;
            let room = open.origin.x + open.size.x - BAR_ITEM_PAD - x;
            let text = self.composer_tab_label(ChatHeaderButton::ToggleMaximize);
            label(cx, text, LABEL_WEIGHT, ink, x, room, open);
        }
        let ink = self.bar_button(cx, ChatHeaderButton::DismissReply, dismiss);
        centred_glyph(cx, Icon::Close, dismiss, CHIP_CLEAR + 1.0, ink);
    }

    fn paint_tabs(&self, cx: &mut PaintCx<'_>, rect: Rect, items: [Rect; 3], labelled: bool) {
        let p = &self.palette;
        self.paint_card(cx, rect, BAR_RADIUS, p.border);
        for (tab, item) in TABS.into_iter().zip(items) {
            let ink = self.bar_button(cx, tab, item);
            let icon = match tab {
                ChatHeaderButton::NewChat => Icon::Plus,
                ChatHeaderButton::SessionMenu => Icon::History,
                _ => Icon::PanelLeft,
            };
            let x = item.origin.x + BAR_ITEM_PAD;
            let y = item.origin.y + (item.size.y - BAR_ICON) / 2.0;
            draw_icon(cx.backend, icon, Point2D::new(x, y), BAR_ICON, ink, STROKE);
            if labelled {
                let x = x + BAR_ICON + BAR_ICON_GAP;
                let room = item.origin.x + item.size.x - BAR_ITEM_PAD - x;
                label(
                    cx,
                    self.composer_tab_label(tab),
                    LABEL_WEIGHT,
                    ink,
                    x,
                    room,
                    item,
                );
            }
        }
    }

    /// The step on the left, Stop on the right and, for a turn with a plan,
    /// how much of it is behind along the bottom edge. Nothing moves on its
    /// own: the bar repaints when the turn reports something.
    fn paint_run_bar(&self, cx: &mut PaintCx<'_>, rect: Rect, stop: Rect, status: &RunStatus<'_>) {
        let p = &self.palette;
        self.paint_card(cx, rect, BAR_RADIUS + 1.0, p.border);
        if let Some((step, steps)) = status.progress {
            cx.backend.save();
            cx.backend.clip_round_rect(rect, BAR_RADIUS + 1.0);
            let done = rect.size.x * step as f32 / steps.max(1) as f32;
            let line = Rect::xywh(rect.origin.x, rect.origin.y + rect.size.y - 2.0, done, 2.0);
            cx.backend.fill_rect(line, p.accent);
            cx.backend.restore();
        }
        let mut x = rect.origin.x + RUN_PAD;
        cx.backend.fill_round_rect(
            Rect::xywh(
                x,
                rect.origin.y + (rect.size.y - RUN_DOT) / 2.0,
                RUN_DOT,
                RUN_DOT,
            ),
            RUN_DOT / 2.0,
            p.accent,
        );
        x += RUN_DOT + RUN_GAP;
        let right = stop.origin.x - RUN_GAP;
        let title = status.title.unwrap_or(self.t("chat.status.working"));
        x += label(cx, title, 700, p.text, x, right - x, rect) + RUN_GAP;
        if let Some(detail) = self.run_detail(status) {
            if right - x >= RUN_DETAIL_MIN_W {
                label(cx, &detail, 500, p.text_2, x, right - x, rect);
            }
        }

        let active = self.footer_active(ChatFooterButton::Stop);
        let fill = if active { p.border } else { p.subtle };
        cx.backend.fill_round_rect(stop, 7.0, fill);
        let width = LabelWidths::measuring(&mut *cx.backend).chrome_weighted(
            self.t("settings.mcp.stop"),
            metrics().composer_label_size,
            LABEL_WEIGHT,
        );
        let left = stop.origin.x + (stop.size.x - STOP_ICON - GAP - width) / 2.0;
        let y = stop.origin.y + (stop.size.y - STOP_ICON) / 2.0;
        let at = Point2D::new(left, y);
        draw_icon(cx.backend, Icon::Square, at, STOP_ICON, p.text, STROKE);
        let x = left + STOP_ICON + GAP;
        label(
            cx,
            self.t("settings.mcp.stop"),
            LABEL_WEIGHT,
            p.text,
            x,
            width,
            stop,
        );
    }

    fn run_detail(&self, status: &RunStatus<'_>) -> Option<String> {
        let step = status.progress.map(|(step, steps)| {
            self.t("composer.step")
                .replace("{{step}}", &step.to_string())
                .replace("{{total}}", &steps.to_string())
        });
        match (step, status.detail) {
            (Some(step), Some(detail)) => Some(format!("{step} · {detail}")),
            (Some(step), None) => Some(step),
            (None, detail) => detail.map(str::to_owned),
        }
    }
}

/// The ✕ at the end of a chip.
fn chip_cross(cx: &mut PaintCx<'_>, chip: Rect, ink: Color) {
    let at = Point2D::new(
        chip.origin.x + chip.size.x - CHIP_PAD - CHIP_CLEAR,
        chip.origin.y + (chip.size.y - CHIP_CLEAR) / 2.0,
    );
    draw_icon(cx.backend, Icon::Close, at, CHIP_CLEAR, ink, STROKE);
}
