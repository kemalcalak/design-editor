//! Stroke-section paint and geometry helpers for the property panel.

use crate::theme::Theme;
use crate::util::format_panel_number;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel::NodeSnapshot;
use crate::widgets::property_panel_action::PropertyPanelAction;
use crate::widgets::property_panel_color_variables::paint_color_variable_button;
use crate::widgets::property_panel_inputs::{
    format_color_hex, input_height, input_radius, pad_x, paint_input_with_prefix_focused_state,
    paint_section_divider, paint_section_label, section_header_height, COLOR_VARIABLE_BUTTON_W,
    COLOR_VARIABLE_GAP, SECTION_GAP,
};
use crate::widgets::property_panel_mode_popover as mode_popover;
use crate::widgets::property_panel_sections::{EditContext, PropertyLabels};
use crate::widgets::text_metrics;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout};
use de_editor_core::{PaddingEditMode, PropertyFocus};

const SIDE_GRID_TOP_GAP: f32 = 8.0;
const SIDE_GRID_GAP: f32 = 6.0;
const SECTION_TRAILING_GAP: f32 = 12.0;
const RADIO_SIZE: f32 = 14.0;
const RADIO_GUTTER: f32 = 26.0;

/// Which style rows the Stroke section shows under the alignment row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StrokeStyleRows {
    /// Cap / Join / Dash (#89): only once the node has a stroke, since
    /// they style an existing stroke and nothing else.
    pub styled: bool,
    /// Start / End (#389): a stroked line or a path with an open subpath.
    pub ends: bool,
    /// The Width profile dropdown (#389): a stroked line or path.
    pub profile: bool,
    /// The Miter field (#389): while the effective join is Miter.
    pub miter: bool,
}

impl StrokeStyleRows {
    /// Cap / Join / Dash only.
    pub const STYLED: Self = Self {
        styled: true,
        ends: false,
        profile: false,
        miter: false,
    };

    /// The rows `snapshot`'s stroke shows. Paint, the action walker and
    /// every height helper read this one answer.
    pub fn of(snapshot: &NodeSnapshot) -> Self {
        let style = snapshot.stroke.as_ref().and(snapshot.stroke_style.as_ref());
        Self {
            styled: snapshot.stroke.is_some(),
            ends: style.is_some_and(|s| s.open),
            profile: style.is_some_and(|s| s.profile_applies),
            miter: style.is_some_and(|s| s.join == jian_ops_schema::style::StrokeJoin::Miter),
        }
    }
}

struct StrokeSideGridRefs<'a, 'b> {
    theme: &'a Theme,
    snapshot: &'a NodeSnapshot,
    edit: &'a EditContext<'b>,
}

/// Height of the per-side width grid under the main row (none in
/// Single mode, which keeps the width inline).
fn side_grid_height(mode: PaddingEditMode) -> f32 {
    let rows = match mode {
        PaddingEditMode::Single => return 0.0,
        PaddingEditMode::Axis => 1.0,
        PaddingEditMode::Individual => 2.0,
    };
    SIDE_GRID_TOP_GAP + input_height() * rows + SIDE_GRID_GAP * (rows - 1.0)
}

/// Where the style rows (alignment, …) start: under the main row and
/// the per-side grid. `row_y` is the main row's top.
pub(crate) fn stroke_style_top(row_y: f32, mode: PaddingEditMode) -> f32 {
    row_y + input_height() + side_grid_height(mode)
}

pub(crate) fn stroke_section_body_height(mode: PaddingEditMode, rows: StrokeStyleRows) -> f32 {
    input_height()
        + side_grid_height(mode)
        + crate::widgets::property_panel_stroke_style::stroke_style_rows_height(rows)
        + SECTION_TRAILING_GAP
}

/// The whole Stroke section — header, row(s) and trailing gap.
pub(crate) fn stroke_section_height(mode: PaddingEditMode, rows: StrokeStyleRows) -> f32 {
    crate::widgets::property_panel_inputs::section_header_height()
        + stroke_section_body_height(mode, rows)
        + SECTION_GAP
}

fn side_grid_y(row_y: f32) -> f32 {
    row_y + input_height() + SIDE_GRID_TOP_GAP
}

pub(crate) fn stroke_side_input_rects(
    x: f32,
    row_y: f32,
    width: f32,
    mode: PaddingEditMode,
) -> Vec<(PropertyFocus, Rect)> {
    let usable_w = width - pad_x() * 2.0;
    let half_w = (usable_w - 8.0) / 2.0;
    let grid_y = side_grid_y(row_y);
    let cell = |col: f32, row: f32| Rect {
        origin: Point2D::new(
            x + pad_x() + col * (half_w + 8.0),
            grid_y + row * (input_height() + SIDE_GRID_GAP),
        ),
        size: Point2D::new(half_w, input_height()),
    };
    match mode {
        // Single mode keeps the width inline on the main row — no grid input.
        PaddingEditMode::Single => vec![],
        PaddingEditMode::Axis => vec![
            (PropertyFocus::StrokeRightWidth, cell(0.0, 0.0)),
            (PropertyFocus::StrokeTopWidth, cell(1.0, 0.0)),
        ],
        PaddingEditMode::Individual => vec![
            (PropertyFocus::StrokeTopWidth, cell(0.0, 0.0)),
            (PropertyFocus::StrokeRightWidth, cell(1.0, 0.0)),
            (PropertyFocus::StrokeBottomWidth, cell(0.0, 1.0)),
            (PropertyFocus::StrokeLeftWidth, cell(1.0, 1.0)),
        ],
    }
}

fn stroke_mode_popover_layout(x0: f32, y: f32, width: f32) -> (Rect, Rect, [Rect; 3]) {
    let gear_size = 18.0;
    let gear = Rect {
        origin: Point2D::new(
            x0 + width - pad_x() - gear_size,
            y + section_header_height() / 2.0 - 1.0 - gear_size / 2.0,
        ),
        size: Point2D::new(gear_size, gear_size),
    };
    let pop_box = mode_popover::mode_popover_rect_from_gear(gear, width);
    (gear, pop_box, mode_popover::mode_popover_rows(pop_box))
}

/// The stroke-mode popover row (`PaddingEditMode::ALL` index) an action
/// hovers, for the popover's hover wash. Shared by both hosts.
pub fn stroke_mode_popover_hover_row(action: &PropertyPanelAction) -> Option<usize> {
    match action {
        PropertyPanelAction::SetStrokeMode(mode) => {
            PaddingEditMode::ALL.iter().position(|m| m == mode)
        }
        _ => None,
    }
}

pub(crate) fn push_stroke_action_rects(
    out: &mut Vec<(PropertyPanelAction, Rect)>,
    x0: f32,
    y: f32,
    width: f32,
    mode: PaddingEditMode,
    popover_open: bool,
    style_rows: StrokeStyleRows,
) {
    let (gear, _box, rows) = stroke_mode_popover_layout(x0, y, width);
    out.push((PropertyPanelAction::ToggleStrokeModePopover, gear));
    crate::widgets::property_panel_stroke_style::push_stroke_style_action_rects(
        out,
        x0,
        stroke_style_top(y + section_header_height(), mode),
        width,
        style_rows,
    );
    if popover_open {
        for (i, rect) in rows.into_iter().enumerate() {
            out.push((
                PropertyPanelAction::SetStrokeMode(PaddingEditMode::ALL[i]),
                rect,
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_stroke_mode_popover(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    locale: de_editor_core::Locale,
    active_mode: PaddingEditMode,
    hover: Option<usize>,
    x0: f32,
    y: f32,
    width: f32,
) {
    let (_gear, pop_box, rows) = stroke_mode_popover_layout(x0, y, width);
    mode_popover::paint_mode_popover(
        cx,
        theme,
        locale,
        "stroke.title",
        active_mode,
        hover,
        pop_box,
        &rows,
        RADIO_SIZE,
        RADIO_GUTTER,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn paint_stroke_section(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    edit: &EditContext<'_>,
    labels: &PropertyLabels,
    stroke_variable_ref: Option<&str>,
    show_variable_button: bool,
    x: f32,
    y: f32,
    width: f32,
    mode: PaddingEditMode,
) -> f32 {
    let section_y = y;
    let mut y = paint_section_label(cx, theme, labels.stroke, x, y, width);
    draw_icon(
        cx.backend,
        Icon::Settings,
        // Centre the 14px glyph in its 18×18 gear action rect
        // (x+width-pad_x()-18, section_y+2 — see stroke_mode_popover_layout).
        Point2D::new(
            x + width - pad_x() - 16.0,
            section_y + section_header_height() / 2.0 - 8.0,
        ),
        14.0,
        theme.muted_foreground,
        1.5,
    );
    paint_stroke_main_row(
        cx,
        theme,
        snapshot,
        edit,
        stroke_variable_ref,
        show_variable_button,
        x,
        y,
        width,
        mode,
    );
    // Per-side grid only in Axis / Individual mode; Single keeps the width
    // inline on the main row above (no duplicate input).
    if mode != PaddingEditMode::Single {
        paint_stroke_side_grid(
            cx,
            StrokeSideGridRefs {
                theme,
                snapshot,
                edit,
            },
            x,
            y,
            width,
            mode,
        );
    }
    crate::widgets::property_panel_stroke_style::paint_stroke_style_rows(
        cx,
        theme,
        labels,
        snapshot,
        edit,
        crate::widgets::property_panel_stroke_style::StyleRowsAt {
            x,
            top: stroke_style_top(y, mode),
            width,
        },
    );
    y += stroke_section_body_height(mode, StrokeStyleRows::of(snapshot));
    paint_section_divider(cx, theme, x, y, width);
    y + SECTION_GAP
}

#[allow(clippy::too_many_arguments)]
fn paint_stroke_main_row(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    edit: &EditContext<'_>,
    stroke_variable_ref: Option<&str>,
    show_variable_button: bool,
    x: f32,
    y: f32,
    width: f32,
    mode: PaddingEditMode,
) {
    let usable_w = width - pad_x() * 2.0;
    let stroke_color = snapshot.stroke_swatch_color();
    let stroke_width = snapshot.stroke.map(|s| s.width).unwrap_or(0.0);
    // Inline width only in Single mode; Axis / Individual put the widths in
    // the per-side grid below, so the main row is colour-only there and the
    // hex fills the freed space.
    let inline_width = mode == PaddingEditMode::Single;
    let width_w = if inline_width { 60.0 } else { 0.0 };
    let width_gap = if inline_width { 8.0 } else { 0.0 };
    let variable_w = if show_variable_button {
        COLOR_VARIABLE_BUTTON_W + COLOR_VARIABLE_GAP
    } else {
        0.0
    };
    let hex_rect = Rect {
        origin: Point2D::new(x + pad_x(), y),
        size: Point2D::new(usable_w - width_w - width_gap - variable_w, input_height()),
    };
    let hex_focused = edit.focus == Some(PropertyFocus::StrokeHex);
    cx.backend
        .fill_round_rect(hex_rect, input_radius(), theme.muted);
    if hex_focused && stroke_variable_ref.is_none() {
        cx.backend
            .stroke_round_rect(hex_rect, input_radius(), theme.primary, 1.5);
    }
    cx.backend.fill_round_rect(
        Rect {
            origin: Point2D::new(
                hex_rect.origin.x + 6.0,
                hex_rect.origin.y + crate::widgets::property_panel_inputs::input_inset(16.0),
            ),
            size: Point2D::new(16.0, 16.0),
        },
        3.0,
        stroke_color,
    );
    paint_stroke_hex_text(cx, theme, edit, stroke_variable_ref, stroke_color, hex_rect);
    if show_variable_button {
        paint_color_variable_button(
            cx,
            theme,
            Rect {
                origin: Point2D::new(hex_rect.origin.x + hex_rect.size.x + COLOR_VARIABLE_GAP, y),
                size: Point2D::new(COLOR_VARIABLE_BUTTON_W, input_height()),
            },
            stroke_variable_ref.is_some(),
        );
    }
    // Inline stroke-width input — Single mode only (Axis/Individual put the
    // widths in the per-side grid). PropertyFocus::StrokeWidth edit path.
    if inline_width {
        let width_rect = Rect {
            origin: Point2D::new(hex_rect.origin.x + hex_rect.size.x + variable_w + 8.0, y),
            size: Point2D::new(width_w, input_height()),
        };
        let wval = format_panel_number(stroke_width);
        paint_input_with_prefix_focused_state(
            cx,
            theme,
            width_rect,
            "",
            edit.value_for(PropertyFocus::StrokeWidth, &wval),
            edit.focus == Some(PropertyFocus::StrokeWidth),
            edit.caret_at(PropertyFocus::StrokeWidth),
            edit.select_all_at(PropertyFocus::StrokeWidth),
            edit.input_at(PropertyFocus::StrokeWidth),
            edit.now_ms,
        );
    }
}

fn paint_stroke_hex_text(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    edit: &EditContext<'_>,
    stroke_variable_ref: Option<&str>,
    stroke_color: crate::Color,
    hex_rect: Rect,
) {
    let hex_owned = format_color_hex(stroke_color);
    let variable_text = stroke_variable_ref.map(|name| format!("${name}"));
    let hex_text = variable_text
        .as_deref()
        .unwrap_or_else(|| edit.value_for(PropertyFocus::StrokeHex, &hex_owned));
    let hex_x = hex_rect.origin.x + 30.0;
    // Hex values paint in the mono face (#83); a `$variable` chip stays
    // in the chrome face.
    let family = if stroke_variable_ref.is_some() {
        text_metrics::CHROME_FONT_FAMILY
    } else {
        text_metrics::MONO_FONT_FAMILY
    };
    let painted_hex = stroke_variable_ref.is_none()
        && edit.paint_mono_input_view_at(
            cx,
            theme,
            PropertyFocus::StrokeHex,
            Rect {
                origin: Point2D::new(hex_x, hex_rect.origin.y),
                size: Point2D::new(
                    (hex_rect.origin.x + hex_rect.size.x - 8.0 - hex_x).max(0.0),
                    hex_rect.size.y,
                ),
            },
            12.0,
            0.0,
            hex_rect.origin.y + crate::widgets::property_panel_inputs::input_text_baseline(),
        );
    if painted_hex {
        return;
    }
    let hex_layout = TextLayout::single_run(
        hex_text,
        family,
        12.0,
        (theme.foreground).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    if stroke_variable_ref.is_none() {
        edit.paint_selection_at(
            cx,
            theme,
            PropertyFocus::StrokeHex,
            hex_text,
            hex_x,
            hex_rect.origin.y + crate::widgets::property_panel_inputs::input_text_baseline(),
            12.0,
            hex_rect.origin.x + hex_rect.size.x - 8.0,
        );
    }
    cx.backend.draw_text(
        &hex_layout,
        Point2D::new(
            hex_x,
            hex_rect.origin.y + crate::widgets::property_panel_inputs::input_text_baseline(),
        ),
    );
    if stroke_variable_ref.is_none() {
        if let Some(pos) = edit.caret_at(PropertyFocus::StrokeHex) {
            let w = text_metrics::measure_in_family(
                cx.backend,
                &hex_text[..pos.min(hex_text.len())],
                12.0,
                family,
            );
            cx.backend.fill_rect(
                Rect {
                    origin: Point2D::new(hex_x + w, hex_rect.origin.y + 6.0),
                    size: Point2D::new(1.5, hex_rect.size.y - 12.0),
                },
                theme.foreground,
            );
        }
    }
}

fn paint_stroke_side_grid(
    cx: &mut PaintCx<'_>,
    refs: StrokeSideGridRefs<'_, '_>,
    x: f32,
    row_y: f32,
    width: f32,
    mode: PaddingEditMode,
) {
    let widths = refs.snapshot.stroke_side_widths();
    for (focus, rect) in stroke_side_input_rects(x, row_y, width, mode) {
        let label = stroke_side_label(mode, focus);
        let value = match focus {
            PropertyFocus::StrokeTopWidth => widths[0],
            PropertyFocus::StrokeRightWidth => widths[1],
            PropertyFocus::StrokeBottomWidth => widths[2],
            PropertyFocus::StrokeLeftWidth => widths[3],
            _ => 0.0,
        };
        let value = format_panel_number(value);
        paint_input_with_prefix_focused_state(
            cx,
            refs.theme,
            rect,
            label,
            refs.edit.value_for(focus, &value),
            refs.edit.focus == Some(focus),
            refs.edit.caret_at(focus),
            refs.edit.select_all_at(focus),
            refs.edit.input_at(focus),
            refs.edit.now_ms,
        );
    }
}

fn stroke_side_label(mode: PaddingEditMode, focus: PropertyFocus) -> &'static str {
    match mode {
        PaddingEditMode::Single => "",
        PaddingEditMode::Axis => match focus {
            PropertyFocus::StrokeRightWidth | PropertyFocus::StrokeLeftWidth => "H",
            _ => "V",
        },
        PaddingEditMode::Individual => match focus {
            PropertyFocus::StrokeTopWidth => "T",
            PropertyFocus::StrokeRightWidth => "R",
            PropertyFocus::StrokeBottomWidth => "B",
            PropertyFocus::StrokeLeftWidth => "L",
            _ => "",
        },
    }
}
