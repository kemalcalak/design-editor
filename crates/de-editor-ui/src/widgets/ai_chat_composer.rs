//! The composer over the canvas (#402): one line at the bottom of the
//! window while the conversation itself lives in the Agent tab.
//!
//! From the bottom up: the pill (add, what the request is about, the draft,
//! the model, send), a small bar while the pill has focus (open the chat,
//! a new chat, earlier ones), while an agent works (its step, Stop) or once
//! a turn ended with the chat closed (its first line, Open chat, ✕), and
//! a band when an agent asks for permission or lacks its MCP setup.
//!
//! The draft stays on the pill's line until it no longer fits there; then
//! the text takes full-width rows of its own above the controls. That one
//! rule reads the width the text would have on the line, never the width
//! it has now, so the pill cannot flip between the two shapes.
//!
//! Everything is anchored to the bottom edge of the rect the host passes
//! in, so [`AIChatPlaceholder::composer_only_height`] is this same layout
//! asked where its top is.

use super::ai_chat_composer_run::RunStatus;
use super::ai_chat_composer_text::{self as draft, ComposerText};
use super::ai_chat_mcp_notice::MCP_NOTICE_ROW_HEIGHT;
use super::ai_chat_panel::AIChatPlaceholder;
use super::ai_chat_panel_controls::ATTACHMENT_ROW_HEIGHT;
use super::ai_chat_style_receipt::StyleReceipt;
use super::chrome_density::{self, metrics, DensityScope};
use super::label_widths::LabelWidths;
use crate::{Point2D, Rect};
use de_editor_core::ChatHeaderButton;

/// Space between the pill, the bar and the band.
const STACK_GAP: f32 = 6.0;
/// Space between two controls on the pill's row.
pub(crate) const GAP: f32 = 6.0;
/// Inset of the text rows and the attachment strip from the card's sides,
/// clear of its round corners.
const TEXT_INSET: f32 = 14.0;
const TEXT_PAD_TOP: f32 = 10.0;
const ATTACHMENT_PAD_TOP: f32 = 7.0;
/// Narrowest the draft's field gets before a neighbour gives way (a longer
/// placeholder asks for more).
const FIELD_MIN_W: f32 = 96.0;

pub(crate) const LABEL_WEIGHT: u16 = 600;
/// Inside a chip: padding, glyph, the ✕ and the space between them.
pub(crate) const CHIP_PAD: f32 = 8.0;
pub(crate) const CHIP_GAP: f32 = 5.0;
pub(crate) const CHIP_ICON: f32 = 12.0;
pub(crate) const CHIP_CLEAR: f32 = 11.0;
/// Narrowest a selection chip is with its label.
const SELECTION_LABEL_MIN_W: f32 = 72.0;
const SELECTION_MAX_W: f32 = 168.0;
/// The style chip shows this many of the style's colours.
pub(crate) const STYLE_SWATCHES: usize = 4;
/// A style without colours is named instead, up to this width.
const STYLE_NAME_MAX_W: f32 = 96.0;
pub(crate) const SWATCH: f32 = 10.0;
pub(crate) const SWATCH_GAP: f32 = 2.0;
/// Inside the model button.
pub(crate) const MODEL_PAD: f32 = 6.0;
pub(crate) const MODEL_GAP: f32 = 4.0;
pub(crate) const CHEVRON: f32 = 12.0;
const MODEL_NAME_MAX_W: f32 = 130.0;
/// Inside the bar's buttons.
pub(crate) const BAR_PAD: f32 = 4.0;
pub(crate) const BAR_ITEM_PAD: f32 = 10.0;
pub(crate) const BAR_ICON: f32 = 13.0;
pub(crate) const BAR_ICON_GAP: f32 = 6.0;
/// Least room for the reply's line, its icon and padding included.
const REPLY_LINE_MIN_W: f32 = 180.0;
const STOP_PAD: f32 = 10.0;
pub(crate) const STOP_ICON: f32 = 12.0;

/// The chip naming the canvas selection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SelectionChip {
    pub(crate) rect: Rect,
    /// Off on a row too tight for even a cut name: the glyph alone.
    pub(crate) labelled: bool,
    /// The ✕, there while the composer has focus.
    pub(crate) clear: Option<Rect>,
}

/// What sits right above the pill.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ComposerBar {
    /// Focused: Open chat, New chat, Earlier.
    Tabs {
        rect: Rect,
        items: [Rect; 3],
        /// Off when the three labels do not fit the pill's width.
        labelled: bool,
    },
    /// An agent works on this chat.
    Run { rect: Rect, stop: Rect },
    /// A turn ended while the chat was closed.
    Reply {
        rect: Rect,
        open: Rect,
        /// Off when the label would leave the line too little room.
        labelled: bool,
        dismiss: Rect,
    },
}

impl ComposerBar {
    pub(crate) fn rect(&self) -> Rect {
        match self {
            ComposerBar::Tabs { rect, .. }
            | ComposerBar::Run { rect, .. }
            | ComposerBar::Reply { rect, .. } => *rect,
        }
    }
}

/// The bar's three ways into the conversation, in order.
pub(crate) const TABS: [ChatHeaderButton; 3] = [
    ChatHeaderButton::ToggleMaximize,
    ChatHeaderButton::NewChat,
    ChatHeaderButton::SessionMenu,
];

/// Every box of the composer, for one frame or one event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ComposerLayout {
    /// The pill; a taller card once the draft or a file needs the room.
    pub(crate) card: Rect,
    /// The draft: beside the controls, or its own rows above them.
    pub(crate) field: Rect,
    pub(crate) stacked: bool,
    pub(crate) attachments: Option<Rect>,
    pub(crate) plus: Rect,
    /// The style in force, when the row has room to say so.
    pub(crate) style: Option<Rect>,
    pub(crate) selection: Option<SelectionChip>,
    pub(crate) model: Rect,
    /// Off on a tight row: the model button is its glyph alone.
    pub(crate) model_labelled: bool,
    pub(crate) send: Rect,
    pub(crate) bar: Option<ComposerBar>,
    /// The permission prompt or the MCP notice.
    pub(crate) band: Option<Rect>,
}

impl ComposerLayout {
    fn top(&self) -> f32 {
        let boxes = [Some(self.card), self.bar.map(|bar| bar.rect()), self.band];
        boxes
            .into_iter()
            .flatten()
            .map(|rect| rect.origin.y)
            .fold(f32::INFINITY, f32::min)
    }

    /// Whether `point` is on something the composer paints. The bar is
    /// narrower than the pill, and beside it the canvas shows through.
    pub(crate) fn contains(&self, point: Point2D) -> bool {
        self.card.contains(point)
            || self.bar.is_some_and(|bar| bar.rect().contains(point))
            || self.band.is_some_and(|band| band.contains(point))
    }
}

/// The controls on the pill's row, before they are placed.
#[derive(Clone, Copy)]
struct Row {
    style: f32,
    selection: f32,
    selection_labelled: bool,
    model: f32,
    model_labelled: bool,
    /// What is left for the draft between the chips and the model; negative
    /// when they do not even fit side by side.
    field: f32,
}

/// The ✕ at the right end of a chip: the glyph, with the chip's end padding
/// and height as its target.
pub(crate) fn chip_clear(chip: Rect) -> Rect {
    let width = CHIP_CLEAR + CHIP_PAD + CHIP_GAP / 2.0;
    Rect::xywh(
        chip.origin.x + chip.size.x - width,
        chip.origin.y,
        width,
        chip.size.y,
    )
}

/// Width of a style chip: its colours, or its name when it has none.
fn style_chip_width(receipt: &StyleReceipt, widths: &mut LabelWidths<'_>) -> f32 {
    let shown = receipt.swatches.len().min(STYLE_SWATCHES);
    let body = if shown == 0 {
        widths
            .chrome_weighted(&receipt.name, metrics().composer_label_size, LABEL_WEIGHT)
            .min(STYLE_NAME_MAX_W)
    } else {
        shown as f32 * (SWATCH + SWATCH_GAP) - SWATCH_GAP
    };
    let clear = if receipt.clearable {
        CHIP_GAP + CHIP_CLEAR
    } else {
        0.0
    };
    CHIP_PAD * 2.0 + body + clear
}

impl AIChatPlaceholder<'_> {
    pub(crate) fn density_scope(&self) -> DensityScope {
        chrome_density::enter(self.density)
    }

    pub(crate) fn t(&self, key: &'static str) -> &'static str {
        de_i18n::translate(self.locale, key)
    }

    /// The composer inside `rect`, sized from the labels paint measured.
    pub(crate) fn composer_layout(&self, rect: Rect) -> ComposerLayout {
        self.composer_layout_with(rect, &mut LabelWidths::cached())
    }

    /// [`composer_layout`](Self::composer_layout) through `widths`: paint
    /// passes a measuring pass, every hit-test the cached one.
    pub(crate) fn composer_layout_with(
        &self,
        rect: Rect,
        widths: &mut LabelWidths<'_>,
    ) -> ComposerLayout {
        let _density = self.density_scope();
        let m = metrics();
        let (left, width) = (rect.origin.x, rect.size.x);
        let bottom = rect.origin.y + rect.size.y;
        let row_h = m.composer_bar_height;
        let control = m.composer_control_size;
        // The row's ends clear the pill's round corners by the same step
        // the round buttons sit from its top and bottom, less one point.
        let end = (row_h - control) / 2.0 - 1.0;

        let field_min = self.field_min(widths);
        let inline = self.composer_row(width - end * 2.0, field_min, widths);
        let input = &self.state.input;
        let line_w = draft::text_width(widths, input.text(), m.composer_text_size)
            + input.composition().map_or(0.0, |composition| {
                draft::text_width(widths, &composition.text, m.composer_text_size)
            });
        let stacked = input.text().contains('\n') || line_w > inline.field;
        let row = if stacked {
            self.composer_row(width - end * 2.0, 0.0, widths)
        } else {
            inline
        };

        let text_w = (width - TEXT_INSET * 2.0).max(0.0);
        let text_h = if stacked {
            let lines = draft::wrap(widths, input.text(), m.composer_text_size, text_w).len();
            draft::visible_rows(lines) as f32 * draft::line_height(m.composer_text_size)
        } else {
            0.0
        };
        let attach_h = if self.state.pending_attachments.is_empty() {
            0.0
        } else {
            ATTACHMENT_PAD_TOP + ATTACHMENT_ROW_HEIGHT
        };
        let stacked_h = if stacked { TEXT_PAD_TOP + text_h } else { 0.0 };
        let card_h = attach_h + stacked_h + row_h;
        let card = Rect::xywh(left, bottom - card_h, width, card_h);

        // The controls, centred on the bottom row.
        let middle = bottom - row_h / 2.0;
        let at = |x: f32, w: f32, h: f32| Rect::xywh(x, middle - h / 2.0, w, h);
        let plus = at(left + end, control, control);
        let mut x = plus.origin.x + control + GAP;
        let mut chip = |w: f32| {
            let rect = at(x, w, m.composer_chip_height);
            x += w + GAP;
            rect
        };
        let style = (row.style > 0.0).then(|| chip(row.style));
        let selection = (row.selection > 0.0).then(|| {
            let rect = chip(row.selection);
            SelectionChip {
                rect,
                labelled: row.selection_labelled,
                clear: self.state.focused.then(|| chip_clear(rect)),
            }
        });
        let send = at(left + width - end - control, control, control);
        let model = at(send.origin.x - GAP - row.model, row.model, control - 2.0);
        let field = if stacked {
            Rect::xywh(left + TEXT_INSET, bottom - row_h - text_h, text_w, text_h)
        } else {
            Rect::xywh(x, bottom - row_h, row.field.max(0.0), row_h)
        };
        let attachments = (attach_h > 0.0).then(|| {
            Rect::xywh(
                left + TEXT_INSET,
                card.origin.y + ATTACHMENT_PAD_TOP,
                text_w,
                ATTACHMENT_ROW_HEIGHT,
            )
        });

        let bar = self.composer_bar(card, widths);
        let below_band = bar.map_or(card, |bar| bar.rect());
        let band = (self.permission.is_some() || self.mcp_notice.is_some()).then(|| {
            Rect::xywh(
                left,
                below_band.origin.y - STACK_GAP - MCP_NOTICE_ROW_HEIGHT,
                width,
                MCP_NOTICE_ROW_HEIGHT,
            )
        });
        ComposerLayout {
            card,
            field,
            stacked,
            attachments,
            plus,
            style,
            selection,
            model,
            model_labelled: row.model_labelled,
            send,
            bar,
            band,
        }
    }

    /// Size the pill's row for `room` px between its two round corners,
    /// leaving the draft at least `field_min`.
    ///
    /// Too little room is taken back in the order a person would miss it
    /// least: the selection's name is cut, the style chip goes (focus
    /// widens the pill and brings it back), the model keeps only its glyph,
    /// the selection keeps only its glyph. The link to add a provider goes
    /// after the selection's name: without a model it is the one thing to
    /// press.
    fn composer_row(&self, room: f32, field_min: f32, widths: &mut LabelWidths<'_>) -> Row {
        let m = metrics();
        let label = m.composer_label_size;
        let free = room - m.composer_control_size * 2.0 - GAP * 2.0;
        let clear = if self.state.focused {
            CHIP_GAP + CHIP_CLEAR
        } else {
            0.0
        };
        let glyph_chip = CHIP_PAD * 2.0 + CHIP_ICON + clear;
        let selection = if self.selected_count > 0 {
            let name = widths.chrome_weighted(&self.selection_chip_label(), label, LABEL_WEIGHT);
            (glyph_chip + CHIP_GAP + name).min(SELECTION_MAX_W)
        } else {
            0.0
        };
        let style = self
            .style_receipt
            .as_ref()
            .map_or(0.0, |receipt| style_chip_width(receipt, widths));
        let model_glyph = MODEL_PAD * 2.0 + CHEVRON;
        let (name, name_max) = if self.usable_agent {
            (self.model_name.as_str(), MODEL_NAME_MAX_W)
        } else {
            (self.label_no_models.as_str(), f32::INFINITY)
        };
        // Connected, with no model listed yet: nothing to name.
        let named = !name.is_empty();
        let model = model_glyph
            + MODEL_GAP
            + widths
                .chrome_weighted(name, label, LABEL_WEIGHT)
                .min(name_max);

        let fit = |style: f32, selection_labelled: bool, model_labelled: bool| {
            let model_labelled = model_labelled && named;
            let model = if model_labelled { model } else { model_glyph };
            let style_w = if style > 0.0 { style + GAP } else { 0.0 };
            let before = free - model - GAP - style_w;
            let (chip, labelled) = if selection <= 0.0 {
                (0.0, false)
            } else if selection_labelled {
                let least = selection.min(SELECTION_LABEL_MIN_W + clear);
                let want = (before - GAP - field_min).clamp(least, selection);
                (want, true)
            } else {
                (glyph_chip, false)
            };
            let chip_w = if chip > 0.0 { chip + GAP } else { 0.0 };
            Row {
                style,
                selection: chip,
                selection_labelled: labelled,
                model,
                model_labelled,
                field: before - chip_w,
            }
        };
        let tight = if self.usable_agent {
            fit(0.0, true, false)
        } else {
            fit(0.0, false, true)
        };
        [fit(style, true, true), fit(0.0, true, true), tight]
            .into_iter()
            .find(|row| row.field >= field_min)
            .unwrap_or_else(|| fit(0.0, false, false))
    }

    fn composer_bar(&self, card: Rect, widths: &mut LabelWidths<'_>) -> Option<ComposerBar> {
        let m = metrics();
        let label = m.composer_label_size;
        let centred = |w: f32, h: f32| {
            Rect::xywh(
                card.origin.x + (card.size.x - w) / 2.0,
                card.origin.y - STACK_GAP - h,
                w,
                h,
            )
        };
        if self.run_status.is_some() {
            let rect = centred(m.composer_run_width.min(card.size.x), m.composer_run_height);
            let height = m.composer_chip_height;
            let width = STOP_PAD * 2.0
                + STOP_ICON
                + BAR_ICON_GAP
                + widths.chrome_weighted(self.t("settings.mcp.stop"), label, LABEL_WEIGHT);
            let inset = (rect.size.y - height) / 2.0;
            let stop = Rect::xywh(
                rect.origin.x + rect.size.x - inset - width,
                rect.origin.y + inset,
                width,
                height,
            );
            return Some(ComposerBar::Run { rect, stop });
        }
        let glyph = BAR_ITEM_PAD * 2.0 + BAR_ICON;
        // Focused or not: the reply may be what the next words answer.
        if self.reply_notice.is_some() {
            let rect = centred(m.composer_run_width.min(card.size.x), m.composer_run_height);
            let height = m.composer_chip_height;
            let inset = (rect.size.y - height) / 2.0;
            let y = rect.origin.y + inset;
            let dismiss = Rect::xywh(
                rect.origin.x + rect.size.x - inset - height,
                y,
                height,
                height,
            );
            let full = glyph
                + BAR_ICON_GAP
                + widths.chrome_weighted(self.t("composer.openChat"), label, LABEL_WEIGHT);
            let labelled = rect.size.x - full - height - inset * 2.0 >= REPLY_LINE_MIN_W;
            let width = if labelled { full } else { glyph };
            let open = Rect::xywh(dismiss.origin.x - 2.0 - width, y, width, height);
            return Some(ComposerBar::Reply {
                rect,
                open,
                labelled,
                dismiss,
            });
        }
        if !self.state.focused {
            return None;
        }
        let full = TABS.map(|tab| {
            glyph
                + BAR_ICON_GAP
                + widths.chrome_weighted(self.composer_tab_label(tab), label, LABEL_WEIGHT)
        });
        let labelled = full.iter().sum::<f32>() + BAR_PAD * 2.0 <= card.size.x;
        let sizes = if labelled { full } else { [glyph; 3] };
        let height = m.composer_tabs_height;
        let rect = centred(sizes.iter().sum::<f32>() + BAR_PAD * 2.0, height);
        let mut x = rect.origin.x + BAR_PAD;
        let items = sizes.map(|w| {
            let item = Rect::xywh(
                x,
                rect.origin.y + BAR_PAD - 1.0,
                w,
                height - BAR_PAD * 2.0 + 2.0,
            );
            x += w;
            item
        });
        Some(ComposerBar::Tabs {
            rect,
            items,
            labelled,
        })
    }

    pub(crate) fn composer_tab_label(&self, tab: ChatHeaderButton) -> &'static str {
        self.t(match tab {
            ChatHeaderButton::DismissReply => "updater.dismiss",
            ChatHeaderButton::NewChat => "ai.newChat",
            ChatHeaderButton::SessionMenu => "composer.earlier",
            ChatHeaderButton::ToggleMaximize | ChatHeaderButton::ToggleCollapse => {
                "composer.openChat"
            }
        })
    }

    /// Height of everything the composer shows at `width`.
    pub fn composer_only_height(&self, width: f32) -> f32 {
        self.composer_only_height_with(width, &mut LabelWidths::cached())
    }

    /// [`composer_only_height`](Self::composer_only_height) through
    /// `widths`. The host resolves the rect before paint measured a label
    /// typed or selected since, so with a draft it passes a measuring pass.
    pub fn composer_only_height_with(&self, width: f32, widths: &mut LabelWidths<'_>) -> f32 {
        let floor = Rect::xywh(0.0, 0.0, width, 0.0);
        -self.composer_layout_with(floor, widths).top()
    }

    /// Whether the chat paints something at `point`.
    pub fn surface_contains(&self, rect: Rect, point: Point2D) -> bool {
        rect.contains(point) && (!self.composer_only || self.composer_layout(rect).contains(point))
    }

    /// The box a dropped file lands in: the pill, or the whole panel.
    pub fn drop_target(&self, rect: Rect) -> Rect {
        if self.composer_only {
            self.composer_layout(rect).card
        } else {
            rect
        }
    }

    pub(crate) fn composer_text(
        &self,
        layout: &ComposerLayout,
        widths: &mut LabelWidths<'_>,
    ) -> ComposerText {
        let _density = self.density_scope();
        ComposerText::new(
            self.state,
            layout.field,
            metrics().composer_text_size,
            widths,
        )
    }

    pub(crate) fn composer_can_send(&self) -> bool {
        !self.state.available_models.is_empty()
            && self.run_status.is_none()
            && (!self.state.input.text().trim().is_empty()
                || !self.state.pending_attachments.is_empty())
    }

    /// What the empty field asks for, longest wording first.
    fn placeholders(&self) -> &'static [&'static str] {
        if self.selected_count > 0 {
            &[
                "composer.placeholder.selection",
                "composer.placeholder.short",
            ]
        } else {
            &[
                "composer.placeholder.describe",
                "chat.placeholder",
                "composer.placeholder.short",
            ]
        }
    }

    /// Narrowest the field gets while a neighbour can still give way: the
    /// shortest wording stays whole.
    fn field_min(&self, widths: &mut LabelWidths<'_>) -> f32 {
        let size = metrics().composer_text_size;
        self.placeholders()
            .iter()
            .map(|key| widths.chrome_weighted(self.t(key), size, draft::COMPOSER_TEXT_WEIGHT))
            .fold(f32::INFINITY, f32::min)
            .max(FIELD_MIN_W)
    }

    /// The longest wording of the placeholder that `room` holds whole.
    pub(crate) fn composer_placeholder(
        &self,
        room: f32,
        widths: &mut LabelWidths<'_>,
    ) -> &'static str {
        let _density = self.density_scope();
        let size = metrics().composer_text_size;
        self.placeholders()
            .iter()
            .map(|key| self.t(key))
            .find(|text| widths.chrome_weighted(text, size, draft::COMPOSER_TEXT_WEIGHT) <= room)
            .unwrap_or("")
    }

    pub(crate) fn run(&self) -> Option<&RunStatus<'_>> {
        self.run_status.as_ref()
    }
}
