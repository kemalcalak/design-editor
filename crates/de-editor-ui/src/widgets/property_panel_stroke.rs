//! Stroke-section paint and geometry helpers for the property panel.

use crate::theme::Theme;
use crate::util::format_panel_number;
use crate::widgets::icons::Icon;
use crate::widgets::property_panel::NodeSnapshot;
use crate::widgets::property_panel_action::PropertyPanelAction;
use crate::widgets::property_panel_color_variables::{
    paint_color_variable_button, paint_token_name,
};
use crate::widgets::property_panel_field as field;
use crate::widgets::property_panel_inputs::{
    column_gap, format_color_hex, input_height, input_text_baseline, pad_x, paint_icon_button,
    paint_section_end, paint_section_label, paint_section_label_with_add, section_add_target,
    section_button_rect, section_header_height, section_height, ROW_GAP,
};
use crate::widgets::property_panel_mode_popover as mode_popover;
use crate::widgets::property_panel_sections::{EditContext, PropertyLabels};
use crate::widgets::property_panel_visibility::VisibleSections;
use crate::widgets::text_metrics;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};
use de_editor_core::{ColorTarget, PaddingEditMode, PropertyFocus};

/// The inline width field beside the colour.
const WIDTH_FIELD: f32 = 56.0;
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
    (ROW_GAP + input_height()) * rows
}

/// Where the style rows (alignment, …) start: under the main row and
/// the per-side grid. `row_y` is the main row's top.
pub(crate) fn stroke_style_top(row_y: f32, mode: PaddingEditMode) -> f32 {
    row_y + input_height() + side_grid_height(mode)
}

/// The whole Stroke section; its title alone until the node has a stroke.
pub(crate) fn stroke_section_height(mode: PaddingEditMode, rows: StrokeStyleRows) -> f32 {
    if !rows.styled {
        return section_height(0.0);
    }
    let style = crate::widgets::property_panel_stroke_style::stroke_style_rows_height(rows);
    section_height(input_height() + side_grid_height(mode) + style)
}

/// The main row: the colour field, the variable button while no variable
/// is bound, and the width in Single mode (the per-side grid holds the
/// widths otherwise, so the colour takes the room).
pub(crate) struct StrokeRowRects {
    pub field: Rect,
    pub swatch: Rect,
    pub swatch_hit: Rect,
    pub value: Rect,
    pub variable: Option<Rect>,
    pub width: Option<Rect>,
}

pub(crate) fn stroke_row_rects(
    x: f32,
    y: f32,
    width: f32,
    mode: PaddingEditMode,
    show_variable: bool,
) -> StrokeRowRects {
    let mut right = x + width - pad_x();
    let width_field = (mode == PaddingEditMode::Single).then(|| {
        right -= WIDTH_FIELD;
        let rect = Rect::xywh(right, y, WIDTH_FIELD, input_height());
        right -= ROW_GAP;
        rect
    });
    let variable = show_variable.then(|| {
        right -= input_height();
        let rect = Rect::xywh(right, y, input_height(), input_height());
        right -= 2.0;
        rect
    });
    let left = x + pad_x();
    let field = Rect::xywh(left, y, (right - left).max(0.0), input_height());
    let (swatch, swatch_hit, value) = crate::widgets::property_panel_fill::color_field_rects(field);
    StrokeRowRects {
        field,
        swatch,
        swatch_hit,
        value,
        variable,
        width: width_field,
    }
}

/// The inputs of the section starting at `top`.
pub(crate) fn push_stroke_input_rects(
    out: &mut Vec<(PropertyFocus, Rect)>,
    visible: &VisibleSections,
    x: f32,
    top: f32,
    width: f32,
) {
    if !visible.stroke_style_rows.styled {
        return;
    }
    let mode = visible.stroke_edit_mode;
    let y = top + section_header_height();
    let row = stroke_row_rects(x, y, width, mode, visible.stroke_shows_variable());
    if !visible.stroke_variable_bound {
        out.push((PropertyFocus::StrokeHex, row.field));
    }
    out.extend(row.width.map(|rect| (PropertyFocus::StrokeWidth, rect)));
    out.extend(stroke_side_input_rects(x, y, width, mode));
    out.extend(
        crate::widgets::property_panel_stroke_style::stroke_style_input_rects(
            x,
            stroke_style_top(y, mode),
            width,
            visible.stroke_style_rows,
        ),
    );
}

fn side_grid_y(row_y: f32) -> f32 {
    row_y + input_height() + ROW_GAP
}

pub(crate) fn stroke_side_input_rects(
    x: f32,
    row_y: f32,
    width: f32,
    mode: PaddingEditMode,
) -> Vec<(PropertyFocus, Rect)> {
    let usable_w = width - pad_x() * 2.0;
    let half_w = (usable_w - column_gap()) / 2.0;
    let grid_y = side_grid_y(row_y);
    let cell = |col: f32, row: f32| Rect {
        origin: Point2D::new(
            x + pad_x() + col * (half_w + column_gap()),
            grid_y + row * (input_height() + ROW_GAP),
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

/// The gear that picks which sides take a width, and its popover.
fn stroke_mode_popover_layout(x0: f32, y: f32, width: f32) -> (Rect, Rect, [Rect; 3]) {
    let gear = section_button_rect(x0, y, width, 1);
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

/// The buttons of the section starting at `y`: "+" while there is no
/// stroke, else the gear, remove, the colour and the style rows.
pub(crate) fn push_stroke_action_rects(
    out: &mut Vec<(PropertyPanelAction, Rect)>,
    visible: &VisibleSections,
    x0: f32,
    y: f32,
    width: f32,
) {
    let end_button = section_add_target(x0, y, width);
    let style_rows = visible.stroke_style_rows;
    if !style_rows.styled {
        out.push((PropertyPanelAction::AddStroke, end_button));
        return;
    }
    let mode = visible.stroke_edit_mode;
    let (gear, _box, rows) = stroke_mode_popover_layout(x0, y, width);
    out.push((PropertyPanelAction::ToggleStrokeModePopover, gear));
    out.push((PropertyPanelAction::RemoveStroke, end_button));
    let row_y = y + section_header_height();
    let row = stroke_row_rects(x0, row_y, width, mode, visible.stroke_shows_variable());
    let variables = PropertyPanelAction::ToggleColorVariablePicker(ColorTarget::Stroke);
    if visible.stroke_variable_bound {
        // The bound variable's name opens the list it came from.
        out.push((variables, row.field));
    } else {
        out.push((
            PropertyPanelAction::OpenColorPicker(ColorTarget::Stroke),
            row.swatch_hit,
        ));
        out.extend(row.variable.map(|rect| (variables, rect)));
    }
    crate::widgets::property_panel_stroke_style::push_stroke_style_action_rects(
        out,
        x0,
        stroke_style_top(row_y, mode),
        width,
        style_rows,
    );
    if visible.stroke_mode_popover_open {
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
    top: f32,
    width: f32,
    mode: PaddingEditMode,
) -> f32 {
    let style_rows = StrokeStyleRows::of(snapshot);
    let height = stroke_section_height(mode, style_rows);
    if !style_rows.styled {
        paint_section_label_with_add(cx, theme, labels.stroke, x, top, width);
        return paint_section_end(cx, theme, x, top, width, height);
    }
    let y = paint_section_label(cx, theme, labels.stroke, x, top, width);
    let color = theme.muted_foreground;
    for (slot, icon) in [(1, Icon::Settings), (0, Icon::Minus)] {
        let button = section_button_rect(x, top, width, slot);
        paint_icon_button(cx, button, icon, 13.0, color);
    }
    let row = stroke_row_rects(x, y, width, mode, show_variable_button);
    paint_stroke_color(cx, theme, snapshot, edit, stroke_variable_ref, &row);
    if let Some(rect) = row.variable {
        paint_color_variable_button(cx, theme, rect);
    }
    if let Some(rect) = row.width {
        let value = format_panel_number(snapshot.stroke.map_or(0.0, |s| s.width));
        let focus = PropertyFocus::StrokeWidth;
        edit.paint_labeled(cx, theme, focus, rect, "", &value, None);
    }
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
    paint_section_end(cx, theme, x, top, width, height)
}

/// The colour field: a bound variable's name, or the hex.
fn paint_stroke_color(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    edit: &EditContext<'_>,
    variable: Option<&str>,
    row: &StrokeRowRects,
) {
    let focus = PropertyFocus::StrokeHex;
    let color = snapshot.stroke_swatch_color();
    let focused = variable.is_none() && edit.focus == Some(focus);
    field::paint_frame(cx, theme, row.field, focused);
    let radius = crate::widgets::property_panel_fill::SWATCH_RADIUS;
    cx.backend.fill_round_rect(row.swatch, radius, color);
    cx.backend
        .stroke_round_rect(row.swatch, radius, theme.border, 1.0);
    if let Some(name) = variable {
        paint_token_name(cx, theme, row.value, name);
        return;
    }
    let baseline = row.field.origin.y + input_text_baseline();
    if edit.paint_mono_input_view_at(cx, theme, focus, row.value, 12.0, 0.0, baseline) {
        return;
    }
    let hex = format_color_hex(color);
    crate::widgets::property_panel_fill::paint_row_text(
        cx,
        theme,
        edit.value_for(focus, &hex),
        text_metrics::MONO_FONT_FAMILY,
        row.value,
        baseline,
    );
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
        refs.edit
            .paint_labeled(cx, refs.theme, focus, rect, label, &value, None);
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
