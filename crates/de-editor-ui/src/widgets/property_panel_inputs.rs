//! Shared paint primitives for the property-panel sections —
//! section headers, dividers, the various input pills, and the
//! standalone `format_color_hex` helper.
//!
//! Pulled out of `property_panel_sections.rs` to keep that file
//! under the 800-line workspace ceiling. Every helper is callable
//! from any section paint module via `super::property_panel_inputs::*`.

use crate::theme::Theme;
use crate::widgets::chrome_density::metrics;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel_field::{paint_field, Field, FieldEdit, Lead};
use crate::widgets::PaintCx;
use crate::{Color, Point2D, Rect, TextLayout};
use jian_core::text_input::TextInputState;

pub(crate) use crate::widgets::property_panel_text_input::paint_text_input_view_value;

/// Left and right inset of every panel row.
pub fn pad_x() -> f32 {
    metrics().panel_pad_x
}
/// From the hairline that ends a section to the next section's title.
pub fn section_gap() -> f32 {
    metrics().section_lead
}
/// From a section's last row to its hairline.
pub fn section_bottom() -> f32 {
    metrics().section_bottom
}
/// Between two fields side by side.
pub fn column_gap() -> f32 {
    metrics().column_gap
}
/// Between two rows of one section.
pub const ROW_GAP: f32 = 6.0;
/// The title row of a section.
pub fn section_title_height() -> f32 {
    metrics().section_title_height
}
/// Full height of a section that shows its title only.
pub fn section_collapsed_height() -> f32 {
    section_title_height() + metrics().section_collapsed_bottom + section_gap()
}
/// Full height of a section holding `rows` px of rows, or of its title alone
/// when there are none.
pub fn section_height(rows: f32) -> f32 {
    if rows <= 0.0 {
        return section_collapsed_height();
    }
    section_header_height() + rows + section_bottom() + section_gap()
}
/// The rows of a section made of `count` input-high rows.
pub fn stacked_rows(count: usize) -> f32 {
    count as f32 * (input_height() + ROW_GAP) - if count == 0 { 0.0 } else { ROW_GAP }
}
/// Where the first section starts, from the panel's top.
pub fn content_top() -> f32 {
    panel_header_height() + metrics().section_first_lead
}
/// The two equal columns of the row at `y`.
pub fn row_columns(x: f32, y: f32, width: f32) -> [Rect; 2] {
    let half = ((width - pad_x() * 2.0 - column_gap()) / 2.0).max(0.0);
    let left = x + pad_x();
    [left, left + half + column_gap()].map(|x| Rect::xywh(x, y, half, input_height()))
}
/// The full-width field of the row at `y`.
pub fn row_full(x: f32, y: f32, width: f32) -> Rect {
    let usable = (width - pad_x() * 2.0).max(0.0);
    Rect::xywh(x + pad_x(), y, usable, input_height())
}
/// A row of the number fields that carry their label above them in
/// Comfortable: the label's band and the field.
pub fn field_row_height() -> f32 {
    metrics().field_label_height + metrics().field_height
}
/// Between two such rows.
pub fn field_row_gap() -> f32 {
    metrics().field_row_gap
}
/// The field itself in a cell of such a row.
pub fn field_box(cell: Rect) -> Rect {
    let label = metrics().field_label_height;
    Rect::xywh(
        cell.origin.x,
        cell.origin.y + label,
        cell.size.x,
        metrics().field_height,
    )
}
pub fn input_height() -> f32 {
    metrics().input_height
}
/// Baseline of 12 px input text, from an input's top edge. Derived from
/// [`input_height`] so a height change cannot leave text off-centre.
pub fn input_text_baseline() -> f32 {
    input_height() / 2.0 + 4.0
}
/// Top inset that centres `size` px of content (a swatch, a glyph) in an
/// input row.
pub fn input_inset(size: f32) -> f32 {
    (input_height() - size) / 2.0
}
pub const SIZE_CHECK_ROW_HEIGHT: f32 = 22.0;
pub const SIZE_CHECK_BOX_SIZE: f32 = 16.0;

pub const fn size_check_row_height() -> f32 {
    SIZE_CHECK_ROW_HEIGHT
}

pub const fn size_check_box_size() -> f32 {
    SIZE_CHECK_BOX_SIZE
}

pub const fn size_check_label_offset() -> f32 {
    size_check_box_size() + 6.0
}
pub fn input_radius() -> f32 {
    metrics().input_radius
}
pub fn section_header_height() -> f32 {
    metrics().section_header_height
}
pub const COLOR_SWATCH_ACTION_WIDTH: f32 = 28.0;
/// The pinned header band (#30): selection name + kind, or the Code
/// view title + close. Every section y-walk starts below it.
pub fn panel_header_height() -> f32 {
    metrics().panel_header_height
}

/// Side of a section title's icon buttons.
pub const SECTION_BUTTON: f32 = 20.0;

/// Button `slot` of the section title at `y`, counted from the right edge.
pub fn section_button_rect(x: f32, y: f32, width: f32, slot: usize) -> Rect {
    Rect::xywh(
        x + width - pad_x() - SECTION_BUTTON - slot as f32 * (SECTION_BUTTON + 2.0),
        y + (section_title_height() - SECTION_BUTTON) / 2.0,
        SECTION_BUTTON,
        SECTION_BUTTON,
    )
}

/// Hit geometry for the trailing "+" affordance in section headers.
pub fn section_add_target(x: f32, y: f32, width: f32) -> Rect {
    section_button_rect(x, y, width, 0)
}

/// The title row of a section that opens and closes with a click on it.
pub fn section_title_target(x: f32, y: f32, width: f32) -> Rect {
    let usable = (width - pad_x() * 2.0).max(0.0);
    Rect::xywh(x + pad_x(), y, usable, section_title_height())
}

/// Width of the invisible colour-swatch action strip at the start of colour
/// inputs.
pub const fn color_swatch_action_width() -> f32 {
    COLOR_SWATCH_ACTION_WIDTH
}

/// Height of a full-width button row in the component sections.
pub fn create_component_btn_h() -> f32 {
    metrics().button_row_height
}

/// Component / instance accent colours — TS `text-purple-400`
/// (#a855f7) for components, `#9281f7` for instances.
pub const COMPONENT_ACCENT: Color = Color {
    r: 0xA8 as f32 / 255.0,
    g: 0x55 as f32 / 255.0,
    b: 0xF7 as f32 / 255.0,
    a: 1.0,
};
pub const INSTANCE_ACCENT: Color = Color {
    r: 0x92 as f32 / 255.0,
    g: 0x81 as f32 / 255.0,
    b: 0xF7 as f32 / 255.0,
    a: 1.0,
};

pub fn paint_section_label(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    label: &str,
    x: f32,
    y: f32,
    _w: f32,
) -> f32 {
    // #30: section titles are the quieter second text tone, medium, so
    // the values below them carry the weight.
    let label_layout = TextLayout::single_run(
        label,
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        metrics().section_title_size,
        (theme.muted_foreground).to_jian(),
        Point2D::new(0.0, 0.0),
    )
    .with_font_weight(600);
    cx.backend.draw_text(
        &label_layout,
        Point2D::new(x + pad_x(), y + section_title_height() / 2.0 + 4.0),
    );
    y + section_header_height()
}

pub fn paint_section_label_with_add(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    label: &str,
    x: f32,
    y: f32,
    width: f32,
) -> f32 {
    let next_y = paint_section_label(cx, theme, label, x, y, width);
    let button = section_add_target(x, y, width);
    paint_icon_button(cx, button, Icon::Plus, 13.0, theme.muted_foreground);
    next_y
}

/// The title of a section that opens and closes, with the chevron that says
/// which it is. Returns the y of its first row.
pub fn paint_section_disclosure(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    label: &str,
    open: bool,
    x: f32,
    y: f32,
    width: f32,
) -> f32 {
    let next_y = paint_section_label(cx, theme, label, x, y, width);
    let icon = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let button = section_add_target(x, y, width);
    paint_icon_button(cx, button, icon, 13.0, theme.muted_subtle);
    next_y
}

/// Close the section at `top` that is `height` px high: its hairline.
/// Returns the next section's top.
pub fn paint_section_end(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    x: f32,
    top: f32,
    width: f32,
    height: f32,
) -> f32 {
    let next = top + height;
    paint_section_divider(cx, theme, x, next - section_gap(), width);
    next
}

/// `icon` centred in `rect`.
pub fn paint_icon_button(cx: &mut PaintCx<'_>, rect: Rect, icon: Icon, size: f32, color: Color) {
    let inset = Point2D::new((rect.size.x - size) / 2.0, (rect.size.y - size) / 2.0);
    let at = Point2D::new(rect.origin.x + inset.x, rect.origin.y + inset.y);
    draw_icon(cx.backend, icon, at, size, color, 1.4);
}

pub fn paint_section_divider(cx: &mut PaintCx<'_>, theme: &Theme, x: f32, y: f32, width: f32) {
    jian_widgets::components::separator::Separator {
        orientation: jian_widgets::components::separator::Orientation::Horizontal,
        thickness: 1.0,
    }
    .paint(
        cx.backend,
        Rect {
            origin: Point2D::new(x, y),
            size: Point2D::new(width, 1.0),
        },
        theme.border,
    );
}

/// A labelled field from its loose parts, for the callers that hold no
/// [`EditContext`](crate::widgets::property_panel_sections::EditContext).
#[allow(clippy::too_many_arguments)]
pub fn paint_input_with_prefix_focused_state(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    prefix: &str,
    value: &str,
    focused: bool,
    caret: Option<usize>,
    select_all: bool,
    input: Option<&TextInputState>,
    now_ms: u64,
) {
    let field = Field {
        rect,
        lead: Lead::Label(prefix),
        value,
        unit: None,
        tail: 0.0,
    };
    let edit = FieldEdit {
        focused,
        caret,
        select_all,
        input,
        now_ms,
    };
    paint_field(cx, theme, field, edit);
}

/// [`paint_input_with_prefix_focused_state`] with a unit and no label.
#[allow(clippy::too_many_arguments)]
pub fn paint_input_with_suffix_focused_state(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    value: &str,
    unit: &str,
    focused: bool,
    caret: Option<usize>,
    select_all: bool,
    input: Option<&TextInputState>,
    now_ms: u64,
) {
    let field = Field {
        rect,
        lead: Lead::Label(""),
        value,
        unit: Some(unit),
        tail: 0.0,
    };
    let edit = FieldEdit {
        focused,
        caret,
        select_all,
        input,
        now_ms,
    };
    paint_field(cx, theme, field, edit);
}

/// Side of a dropdown's chevron.
const CHEVRON: f32 = 12.0;

/// A field that opens a list: its value and a chevron.
pub fn paint_dropdown(cx: &mut PaintCx<'_>, theme: &Theme, rect: Rect, value: &str) {
    paint_select(cx, theme, rect, None, value, Icon::ChevronDown);
}

/// [`paint_dropdown`] that names what it sets before the value.
pub fn paint_named_select(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    label: &str,
    value: &str,
) {
    let field = Field {
        rect,
        lead: Lead::Label(label),
        value,
        unit: None,
        tail: CHEVRON + metrics().input_label_gap,
    };
    paint_field(cx, theme, field, FieldEdit::default());
    let at = Point2D::new(
        rect.origin.x + rect.size.x - metrics().input_pad - CHEVRON,
        rect.origin.y + (rect.size.y - CHEVRON) / 2.0,
    );
    let color = theme.muted_subtle;
    draw_icon(cx.backend, Icon::ChevronDown, at, CHEVRON, color, 1.4);
}

/// [`paint_dropdown`] with a glyph before the value, in `lead`'s colour.
pub fn paint_select(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    lead: Option<(Icon, Color)>,
    value: &str,
    chevron: Icon,
) {
    use crate::widgets::property_panel_field as field;
    let m = metrics();
    field::paint_frame(cx, theme, rect, false);
    let mut left = rect.origin.x + m.input_pad;
    if let Some((icon, color)) = lead {
        let at = Point2D::new(left, rect.origin.y + (rect.size.y - 13.0) / 2.0);
        draw_icon(cx.backend, icon, at, 13.0, color, 1.4);
        left += 13.0 + m.input_label_gap;
    }
    let chevron_x = rect.origin.x + rect.size.x - m.input_pad - CHEVRON;
    let text = Rect::xywh(
        left,
        rect.origin.y,
        (chevron_x - m.input_label_gap - left).max(0.0),
        rect.size.y,
    );
    let (size, weight) = (field::VALUE_SIZE, field::VALUE_WEIGHT);
    field::paint_in(cx, value, text, size, weight, theme.foreground);
    let at = Point2D::new(chevron_x, rect.origin.y + (rect.size.y - CHEVRON) / 2.0);
    draw_icon(cx.backend, chevron, at, CHEVRON, theme.muted_subtle, 1.4);
}

/// Re-export of the shared `#RRGGBB` formatter under the historical
/// property-panel name so existing call sites stay unchanged.
pub use crate::util::color_to_hex as format_color_hex;
