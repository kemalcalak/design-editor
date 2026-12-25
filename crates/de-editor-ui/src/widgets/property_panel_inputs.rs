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
use crate::widgets::text_metrics;
use crate::widgets::PaintCx;
use crate::{Color, Point2D, Rect, TextLayout};
use jian_core::text_input::TextInputState;

pub(crate) use crate::widgets::property_panel_text_input::paint_text_input_view_value;

/// Left and right inset of every panel row.
pub fn pad_x() -> f32 {
    metrics().panel_pad_x
}
pub const SECTION_GAP: f32 = 8.0;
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
pub const COLOR_VARIABLE_BUTTON_W: f32 = 28.0;
pub const COLOR_VARIABLE_GAP: f32 = 6.0;
pub fn section_header_height() -> f32 {
    metrics().section_header_height
}
pub const COLOR_SWATCH_ACTION_WIDTH: f32 = 28.0;
/// The pinned header band (#30): selection name + kind, or the Code
/// view title + close. Every section y-walk starts below it.
pub fn panel_header_height() -> f32 {
    metrics().panel_header_height
}

/// Hit geometry for the trailing "+" affordance in section headers.
pub fn section_add_target(x: f32, y: f32, width: f32) -> Rect {
    Rect::xywh(x + width - pad_x() - 22.0, y, 28.0, section_header_height())
}

/// Width of the invisible colour-swatch action strip at the start of colour
/// inputs.
pub const fn color_swatch_action_width() -> f32 {
    COLOR_SWATCH_ACTION_WIDTH
}

/// "Create component" button metrics — shared by `paint_create_component`
/// and every layout walker so paint ↔ hit-test ↔ section offsets stay in
/// lockstep. The button + its icon are kept compact (icon size below).
pub const CREATE_COMPONENT_PAD_TOP: f32 = 8.0;
pub fn create_component_btn_h() -> f32 {
    metrics().button_row_height
}
pub const CREATE_COMPONENT_PAD_BOTTOM: f32 = 12.0;
pub const CREATE_COMPONENT_ICON: f32 = 14.0;
/// Total vertical space the create-component block consumes.
pub fn create_component_block_h() -> f32 {
    CREATE_COMPONENT_PAD_TOP + create_component_btn_h() + CREATE_COMPONENT_PAD_BOTTOM
}
/// Gap between the instance variant's two rows (Go to component /
/// Detach instance).
pub const CREATE_COMPONENT_ROW_GAP: f32 = 6.0;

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

/// Vertical space the create-component block consumes for the given
/// button variant — the instance variant stacks a second row. Paint
/// + BOTH layout walkers must read this so y-offsets never drift.
pub fn create_component_block_height(
    state: crate::widgets::property_panel_visibility::ComponentButtonState,
) -> f32 {
    use crate::widgets::property_panel_visibility::ComponentButtonState as S;
    match state {
        // Create component lives in the panel header since #83.
        S::Create => 0.0,
        S::DetachComponent | S::InstanceOverride => create_component_block_h(),
        // Only property offers, which add their own rows.
        S::BindProperty => {
            CREATE_COMPONENT_PAD_TOP + CREATE_COMPONENT_PAD_BOTTOM - CREATE_COMPONENT_ROW_GAP
        }
        S::Instance {
            component_count,
            picker_open,
        } => {
            let swap_rows =
                usize::from(component_count > 0) + if picker_open { component_count } else { 0 };
            create_component_block_h()
                + (1 + swap_rows) as f32 * (create_component_btn_h() + CREATE_COMPONENT_ROW_GAP)
        }
    }
}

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
    .with_font_weight(500);
    cx.backend.draw_text(
        &label_layout,
        Point2D::new(x + pad_x(), y + section_header_height() / 2.0 + 4.0),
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
    draw_icon(
        cx.backend,
        Icon::Plus,
        Point2D::new(
            x + width - pad_x() - 14.0,
            y + section_header_height() / 2.0 - 6.0,
        ),
        14.0,
        theme.muted_foreground,
        1.4,
    );
    next_y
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

pub fn paint_input_with_prefix(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    prefix: &str,
    value: &str,
) {
    paint_input_with_prefix_focused(cx, theme, rect, prefix, value, false, None, false);
}

/// `paint_input_with_prefix` with explicit focus + caret toggle.
#[allow(clippy::too_many_arguments)]
pub fn paint_input_with_prefix_focused(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    prefix: &str,
    value: &str,
    focused: bool,
    caret: Option<usize>,
    select_all: bool,
) {
    paint_input_with_prefix_focused_state(
        cx, theme, rect, prefix, value, focused, caret, select_all, None, 0,
    );
}

/// State-backed variant used while a property input is focused.
/// Non-focused call sites pass `None` and retain the static paint path.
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
    cx.backend
        .fill_round_rect(rect, input_radius(), theme.muted);
    if focused {
        cx.backend
            .stroke_round_rect(rect, input_radius(), theme.primary, 1.5);
    }
    let prefix_layout = TextLayout::single_run(
        prefix,
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        metrics().input_prefix_size,
        (theme.muted_subtle).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend.draw_text(
        &prefix_layout,
        Point2D::new(
            rect.origin.x + 10.0,
            rect.origin.y + rect.size.y / 2.0 + 4.0,
        ),
    );
    let prefix_w = text_metrics::measure_chrome(cx.backend, prefix, metrics().input_prefix_size);
    let value_x = rect.origin.x + 10.0 + prefix_w + 8.0;
    let baseline_y = rect.origin.y + rect.size.y / 2.0 + 4.0;
    if let (true, Some(input)) = (focused, input) {
        paint_text_input_view_value(
            cx,
            theme,
            input,
            Rect {
                origin: Point2D::new(value_x, rect.origin.y),
                size: Point2D::new(
                    (rect.origin.x + rect.size.x - 8.0 - value_x).max(0.0),
                    rect.size.y,
                ),
            },
            12.0,
            0.0,
            baseline_y,
            now_ms,
        );
        return;
    }
    if focused && select_all && !value.is_empty() {
        crate::widgets::text_selection::paint_single_line_selection(
            cx,
            theme,
            value,
            value_x,
            baseline_y,
            12.0,
            rect.origin.x + rect.size.x - 8.0,
        );
    }
    let value_layout = TextLayout::single_run(
        value,
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        12.0,
        (theme.foreground).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend
        .draw_text(&value_layout, Point2D::new(value_x, baseline_y));
    if let Some(pos) = caret {
        let value_w =
            text_metrics::measure_chrome(cx.backend, &value[..pos.min(value.len())], 12.0);
        cx.backend.fill_rect(
            Rect {
                origin: Point2D::new(value_x + value_w, rect.origin.y + 6.0),
                size: Point2D::new(1.5, rect.size.y - 12.0),
            },
            theme.foreground,
        );
    }
}

#[allow(dead_code)]
pub fn paint_input_with_suffix(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    value: &str,
    unit: &str,
) {
    paint_input_with_suffix_focused(cx, theme, rect, value, unit, false, None, false);
}

#[allow(clippy::too_many_arguments)]
pub fn paint_input_with_suffix_focused(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    value: &str,
    unit: &str,
    focused: bool,
    caret: Option<usize>,
    select_all: bool,
) {
    paint_input_with_suffix_focused_state(
        cx, theme, rect, value, unit, focused, caret, select_all, None, 0,
    );
}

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
    cx.backend
        .fill_round_rect(rect, input_radius(), theme.muted);
    if focused {
        cx.backend
            .stroke_round_rect(rect, input_radius(), theme.primary, 1.5);
    }
    let value_x = rect.origin.x + 10.0;
    // Centre the text vertically in the box, whatever its height (the
    // standard input and the compact 20 px gap row both use this).
    let baseline_y = rect.origin.y + rect.size.y / 2.0 + 4.0;
    if let (true, Some(input)) = (focused, input) {
        paint_text_input_view_value(
            cx,
            theme,
            input,
            Rect {
                origin: Point2D::new(value_x, rect.origin.y),
                size: Point2D::new((rect.size.x - 28.0).max(0.0), rect.size.y),
            },
            12.0,
            0.0,
            baseline_y,
            now_ms,
        );
    } else {
        if focused && select_all && !value.is_empty() {
            crate::widgets::text_selection::paint_single_line_selection(
                cx,
                theme,
                value,
                value_x,
                baseline_y,
                12.0,
                rect.origin.x + rect.size.x - 18.0,
            );
        }
        let value_layout = TextLayout::single_run(
            value,
            crate::widgets::text_metrics::CHROME_FONT_FAMILY,
            12.0,
            (theme.foreground).to_jian(),
            Point2D::new(0.0, 0.0),
        );
        cx.backend
            .draw_text(&value_layout, Point2D::new(value_x, baseline_y));
        if let Some(pos) = caret {
            let value_w =
                text_metrics::measure_chrome(cx.backend, &value[..pos.min(value.len())], 12.0);
            cx.backend.fill_rect(
                Rect {
                    origin: Point2D::new(value_x + value_w, rect.origin.y + 6.0),
                    size: Point2D::new(1.5, rect.size.y - 12.0),
                },
                theme.foreground,
            );
        }
    }
    let unit_layout = TextLayout::single_run(
        unit,
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        12.0,
        (theme.muted_foreground).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend.draw_text(
        &unit_layout,
        Point2D::new(rect.origin.x + rect.size.x - 14.0, baseline_y),
    );
}

#[allow(dead_code)]
pub fn paint_input_with_icon(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    icon: Icon,
    value: &str,
    unit: Option<&str>,
) {
    paint_input_with_icon_focused(cx, theme, rect, icon, value, unit, false, None, false);
}

// Paint-context + geometry args threaded through; a struct adds no gain.
#[allow(clippy::too_many_arguments)]
pub fn paint_input_with_icon_focused(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    icon: Icon,
    value: &str,
    unit: Option<&str>,
    focused: bool,
    caret: Option<usize>,
    select_all: bool,
) {
    paint_input_with_icon_focused_state(
        cx, theme, rect, icon, value, unit, focused, caret, select_all, None, 0,
    );
}

// Paint-context + geometry args threaded through; a struct adds no gain.
#[allow(clippy::too_many_arguments)]
pub fn paint_input_with_icon_focused_state(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    icon: Icon,
    value: &str,
    unit: Option<&str>,
    focused: bool,
    caret: Option<usize>,
    select_all: bool,
    input: Option<&TextInputState>,
    now_ms: u64,
) {
    cx.backend
        .fill_round_rect(rect, input_radius(), theme.muted);
    if focused {
        cx.backend
            .stroke_round_rect(rect, input_radius(), theme.primary, 1.5);
    }
    // Icon at 10 px from the left edge — matches the prefix-text
    // inputs (X / Y / W / H), so a row of mixed icon + prefix
    // inputs reads as a single column. Vertically centred in the row.
    draw_icon(
        cx.backend,
        icon,
        Point2D::new(
            rect.origin.x + 10.0,
            rect.origin.y + (rect.size.y - 14.0) / 2.0,
        ),
        14.0,
        theme.muted_foreground,
        1.4,
    );
    let value_x = rect.origin.x + 30.0;
    let baseline_y = rect.origin.y + input_text_baseline();
    let unit_reserved_w = if unit.is_some() { 22.0 } else { 8.0 };
    if let (true, Some(input)) = (focused, input) {
        paint_text_input_view_value(
            cx,
            theme,
            input,
            Rect {
                origin: Point2D::new(value_x, rect.origin.y),
                size: Point2D::new(
                    (rect.origin.x + rect.size.x - unit_reserved_w - value_x).max(0.0),
                    rect.size.y,
                ),
            },
            12.0,
            0.0,
            baseline_y,
            now_ms,
        );
    } else {
        if focused && select_all && !value.is_empty() {
            crate::widgets::text_selection::paint_single_line_selection(
                cx,
                theme,
                value,
                value_x,
                baseline_y,
                12.0,
                rect.origin.x + rect.size.x - 18.0,
            );
        }
        let value_layout = TextLayout::single_run(
            value,
            crate::widgets::text_metrics::CHROME_FONT_FAMILY,
            12.0,
            (theme.foreground).to_jian(),
            Point2D::new(0.0, 0.0),
        );
        cx.backend
            .draw_text(&value_layout, Point2D::new(value_x, baseline_y));
        if let Some(pos) = caret {
            let caret_w =
                text_metrics::measure_chrome(cx.backend, &value[..pos.min(value.len())], 12.0);
            cx.backend.fill_rect(
                Rect {
                    origin: Point2D::new(value_x + caret_w, rect.origin.y + 6.0),
                    size: Point2D::new(1.5, rect.size.y - 12.0),
                },
                theme.foreground,
            );
        }
    }
    if let Some(u) = unit {
        // Unit pinned to the box's right edge — keeps the icon
        // input visually consistent with the suffix-only inputs
        // ("100 %" etc.) where the unit also anchors right.
        let unit_layout = TextLayout::single_run(
            u,
            crate::widgets::text_metrics::CHROME_FONT_FAMILY,
            12.0,
            (theme.muted_foreground).to_jian(),
            Point2D::new(0.0, 0.0),
        );
        cx.backend.draw_text(
            &unit_layout,
            Point2D::new(rect.origin.x + rect.size.x - 14.0, baseline_y),
        );
    }
}

#[allow(dead_code)]
pub fn paint_dropdown(cx: &mut PaintCx<'_>, theme: &Theme, rect: Rect, value: &str) {
    cx.backend
        .fill_round_rect(rect, input_radius(), theme.muted);
    let value_layout = TextLayout::single_run(
        value,
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        12.0,
        (theme.foreground).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend.draw_text(
        &value_layout,
        Point2D::new(rect.origin.x + 12.0, rect.origin.y + input_text_baseline()),
    );
    draw_icon(
        cx.backend,
        Icon::ChevronDown,
        Point2D::new(
            rect.origin.x + rect.size.x - 22.0,
            rect.origin.y + rect.size.y / 2.0 - 9.0,
        ),
        16.0,
        theme.muted_foreground,
        1.4,
    );
}

/// Re-export of the shared `#RRGGBB` formatter under the historical
/// property-panel name so existing call sites stay unchanged.
pub use crate::util::color_to_hex as format_color_hex;
