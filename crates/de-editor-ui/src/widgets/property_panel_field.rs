//! The painter behind every one-line field of the property panel: a label
//! or glyph, the value, its unit, and room at the right for whatever the
//! caller paints there (a sizing mode, a chevron).
//!
//! The value is what the user reads and edits, so it is laid out first and
//! a long translated label is cut with an ellipsis before it.

use std::borrow::Cow;

use de_editor_core::PropertyFocus;
use jian_core::text_input::TextInputState;

use crate::theme::Theme;
use crate::widgets::chrome_density::metrics;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::label_widths::{Fitted, LabelWidths};
use crate::widgets::property_panel_cut_labels as cut_labels;
use crate::widgets::property_panel_inputs::input_radius;
use crate::widgets::property_panel_sections::EditContext;
use crate::widgets::property_panel_text_input::paint_text_input_view_value_weighted;
use crate::widgets::text_metrics::CHROME_FONT_FAMILY;
use crate::widgets::PaintCx;
use crate::{Color, Point2D, Rect, TextLayout};

/// Size and weight of a field's value.
pub const VALUE_SIZE: f32 = 12.0;
pub const VALUE_WEIGHT: u16 = 600;
/// Weight of a field's label.
const LABEL_WEIGHT: u16 = 500;
/// The glyph a field leads with instead of a label.
const GLYPH: f32 = 12.0;
/// A label above its field, and the space under it.
const ABOVE_SIZE: f32 = 12.0;
const ABOVE_GAP: f32 = 4.0;
/// Between the label and the value once they need the room.
const TIGHT_GAP: f32 = 4.0;

/// What stands before the value.
#[derive(Clone, Copy)]
pub enum Lead<'a> {
    Label(&'a str),
    /// A label over the field instead of in it, where the density gives it
    /// the room (`field_label_height`); inside the field elsewhere.
    Above(&'a str),
    Glyph(Icon),
}

/// The live half of a field.
#[derive(Clone, Copy, Default)]
pub struct FieldEdit<'a> {
    pub focused: bool,
    pub caret: Option<usize>,
    pub select_all: bool,
    pub input: Option<&'a TextInputState>,
    pub now_ms: u64,
}

/// One field.
#[derive(Clone, Copy)]
pub struct Field<'a> {
    pub rect: Rect,
    pub lead: Lead<'a>,
    pub value: &'a str,
    pub unit: Option<&'a str>,
    /// Width kept free at the right end.
    pub tail: f32,
}

/// The field's box and focus ring, without its content.
pub fn paint_frame(cx: &mut PaintCx<'_>, theme: &Theme, rect: Rect, focused: bool) {
    cx.backend
        .fill_round_rect(rect, input_radius(), theme.muted);
    if focused {
        cx.backend
            .stroke_round_rect(rect, input_radius(), theme.primary, 1.5);
    }
}

/// `text` at `weight`, cut with an ellipsis where it would pass `max_w`.
pub fn fit<'a>(
    cx: &mut PaintCx<'_>,
    text: &'a str,
    max_w: f32,
    size: f32,
    weight: u16,
) -> Cow<'a, str> {
    match LabelWidths::measuring(cx.backend).fit(text, max_w, size, CHROME_FONT_FAMILY, weight) {
        Fitted::Whole(text) => Cow::Borrowed(text),
        Fitted::Cut(cut) => Cow::Owned(cut.to_string()),
    }
}

/// Width of a chrome run; kept, so a repaint measures nothing.
pub fn width(cx: &mut PaintCx<'_>, text: &str, size: f32, weight: u16) -> f32 {
    LabelWidths::measuring(cx.backend).chrome_weighted(text, size, weight)
}

/// One run of chrome text on `baseline`.
pub fn paint_run(
    cx: &mut PaintCx<'_>,
    text: &str,
    at: Point2D,
    size: f32,
    weight: u16,
    color: Color,
) {
    let run = TextLayout::single_run(
        text,
        CHROME_FONT_FAMILY,
        size,
        color.to_jian(),
        Point2D::ZERO,
    )
    .with_font_weight(weight);
    cx.backend.draw_text(&run, at);
}

/// `text` in `rect`, vertically centred and cut to fit.
pub fn paint_in(
    cx: &mut PaintCx<'_>,
    text: &str,
    rect: Rect,
    size: f32,
    weight: u16,
    color: Color,
) {
    let text = fit(cx, text, rect.size.x, size, weight);
    let at = Point2D::new(
        rect.origin.x,
        jian_widgets::centered_text_baseline_y(rect, size),
    );
    paint_run(cx, &text, at, size, weight, color);
}

/// Paint `field`, live or at rest.
pub fn paint_field(cx: &mut PaintCx<'_>, theme: &Theme, field: Field<'_>, edit: FieldEdit<'_>) {
    let m = metrics();
    let rect = field.rect;
    let Field { value, unit, .. } = field;
    paint_frame(cx, theme, rect, edit.focused);
    let lead = match field.lead {
        Lead::Above(label) if m.field_label_height > 0.0 => {
            let band = Rect::xywh(
                rect.origin.x,
                rect.origin.y - m.field_label_height,
                rect.size.x,
                m.field_label_height - ABOVE_GAP,
            );
            let color = theme.muted_foreground;
            paint_in(cx, label, band, ABOVE_SIZE, LABEL_WEIGHT, color);
            if width(cx, label, ABOVE_SIZE, LABEL_WEIGHT) > band.size.x + 0.5 {
                let below = rect.size.y + m.field_label_height;
                let area = Rect::xywh(band.origin.x, band.origin.y, rect.size.x, below);
                cut_labels::note(area, label);
            }
            Lead::Label("")
        }
        Lead::Above(label) => Lead::Label(label),
        lead => lead,
    };
    cx.backend.save();
    cx.backend.clip_rect(rect);

    let baseline = rect.origin.y + rect.size.y / 2.0 + 4.0;
    let left = rect.origin.x + m.input_pad;
    let mut right = rect.origin.x + rect.size.x - m.input_pad - field.tail;
    let unit_w = unit.map_or(0.0, |unit| width(cx, unit, VALUE_SIZE, VALUE_WEIGHT));
    let value_w = width(cx, value, VALUE_SIZE, VALUE_WEIGHT);
    let value_x = match lead {
        Lead::Label("") => left,
        Lead::Label(label) => {
            let size = m.input_prefix_size;
            let label_w = width(cx, label, size, LABEL_WEIGHT);
            let free = right - left - value_w - unit_w - label_w;
            // Before a translated label loses a letter, it takes the slack
            // around the value: some of the gap and of the right-hand pad.
            let (gap, size) = if free >= m.input_label_gap {
                (m.input_label_gap, size)
            } else {
                (TIGHT_GAP, size - 0.5)
            };
            if gap == TIGHT_GAP && field.tail == 0.0 {
                right += TIGHT_GAP;
            }
            let room = (right - left - value_w - unit_w - gap).max(0.0);
            let whole = label;
            let label = fit(cx, whole, room, size, LABEL_WEIGHT);
            if label != whole {
                cut_labels::note(rect, whole);
            }
            let at = Point2D::new(left, baseline);
            paint_run(cx, &label, at, size, LABEL_WEIGHT, theme.muted_subtle);
            left + width(cx, &label, size, LABEL_WEIGHT) + gap
        }
        Lead::Above(_) => left,
        Lead::Glyph(icon) => {
            let at = Point2D::new(left, rect.origin.y + (rect.size.y - GLYPH) / 2.0);
            draw_icon(cx.backend, icon, at, GLYPH, theme.muted_subtle, 1.4);
            left + GLYPH + m.input_label_gap
        }
    };
    let value_right = right - unit_w;
    if let (true, Some(input)) = (edit.focused, edit.input) {
        let view = Rect::xywh(
            value_x,
            rect.origin.y,
            (value_right - value_x).max(0.0),
            rect.size.y,
        );
        paint_text_input_view_value_weighted(
            cx,
            theme,
            input,
            view,
            VALUE_SIZE,
            baseline,
            edit.now_ms,
            VALUE_WEIGHT,
        );
        if let Some(unit) = unit {
            let at = Point2D::new(value_right, baseline);
            let color = theme.muted_subtle;
            paint_run(cx, unit, at, VALUE_SIZE, VALUE_WEIGHT, color);
        }
        cx.backend.restore();
        return;
    }
    if edit.focused && edit.select_all && !value.is_empty() {
        crate::widgets::text_selection::paint_single_line_selection(
            cx, theme, value, value_x, baseline, VALUE_SIZE, right,
        );
    }
    let shown = fit(
        cx,
        value,
        (value_right - value_x).max(0.0),
        VALUE_SIZE,
        VALUE_WEIGHT,
    );
    let at = Point2D::new(value_x, baseline);
    paint_run(cx, &shown, at, VALUE_SIZE, VALUE_WEIGHT, theme.foreground);
    if let Some(unit) = unit {
        // The unit reads as part of the value: "8%", "45°".
        let at = Point2D::new((value_x + value_w).min(value_right), baseline);
        paint_run(cx, unit, at, VALUE_SIZE, VALUE_WEIGHT, theme.foreground);
    }
    if let Some(caret) = edit.caret {
        let before = &value[..caret.min(value.len())];
        let w = width(cx, before, VALUE_SIZE, VALUE_WEIGHT);
        let caret = Rect::xywh(value_x + w, rect.origin.y + 6.0, 1.5, rect.size.y - 12.0);
        cx.backend.fill_rect(caret, theme.foreground);
    }
    cx.backend.restore();
}

impl<'a> EditContext<'a> {
    /// What [`paint_field`] needs to know about `focus`.
    pub fn field(&self, focus: PropertyFocus) -> FieldEdit<'_> {
        FieldEdit {
            focused: self.focus == Some(focus),
            caret: self.caret_at(focus),
            select_all: self.select_all_at(focus),
            input: self.input_at(focus),
            now_ms: self.now_ms,
        }
    }

    /// Paint the field that edits `focus`: the draft while it has the
    /// keyboard, `field.value` otherwise.
    pub fn paint(
        &self,
        cx: &mut PaintCx<'_>,
        theme: &Theme,
        focus: PropertyFocus,
        field: Field<'_>,
    ) {
        let value = self.value_for(focus, field.value);
        paint_field(cx, theme, Field { value, ..field }, self.field(focus));
    }

    /// [`Self::paint`] for a labelled field with nothing at its right end.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_labeled(
        &self,
        cx: &mut PaintCx<'_>,
        theme: &Theme,
        focus: PropertyFocus,
        rect: Rect,
        label: &str,
        value: &str,
        unit: Option<&str>,
    ) {
        let field = Field {
            rect,
            lead: Lead::Label(label),
            value,
            unit,
            tail: 0.0,
        };
        self.paint(cx, theme, focus, field);
    }

    /// [`Self::paint_labeled`] for the number fields whose label stands above
    /// them in Comfortable.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_number(
        &self,
        cx: &mut PaintCx<'_>,
        theme: &Theme,
        focus: PropertyFocus,
        rect: Rect,
        label: &str,
        value: &str,
        unit: Option<&str>,
    ) {
        let field = Field {
            rect,
            lead: Lead::Above(label),
            value,
            unit,
            tail: 0.0,
        };
        self.paint(cx, theme, focus, field);
    }
}
