//! The Layout section (#402): how the node takes its size and lays out its
//! children, in one place.
//!
//! - W | H, each with its sizing mode (Fixed / Fill / Hug) inside the field;
//! - a text node's growth;
//! - the direction: none, row, column, grid;
//! - with a direction, the 3x3 alignment beside Gap and Pad;
//! - the row gap of a wrapping row, the tracks of a grid (#379).
//!
//! Distribution (Packed / Space between / Space around), Wrap and Clip
//! content sit behind the title's sliders button. [`LayoutRects`] is the one
//! layout paint and both walkers read; every helper takes the section's top.

use crate::theme::Theme;
use crate::util::format_panel_number;
use crate::widgets::icons::Icon;
use crate::widgets::property_panel::{
    LayoutAlignValue, LayoutJustifyValue, NodeSnapshot, PropertyPanelAction, TextGrowthValue,
};
use crate::widgets::property_panel_action::SizingMode;
use crate::widgets::property_panel_field::{self as field, Field, Lead};
use crate::widgets::property_panel_inputs::{
    column_gap, field_box, field_row_gap, field_row_height, input_height, pad_x,
    paint_section_divider, paint_section_label, row_columns, row_full, section_bottom,
    section_button_rect, section_gap, section_header_height,
};
use crate::widgets::property_panel_layout_menu as menu;
use crate::widgets::property_panel_position::paint_toggle;
use crate::widgets::property_panel_sections::{EditContext, PropertyLabels};
use crate::widgets::property_panel_segments::{
    paint_icon_segments, paint_segment_row, segment_rects,
};
use crate::widgets::property_panel_visibility::VisibleSections;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};
use de_editor_core::interaction_edit::InteractionMenuTarget;
use de_editor_core::{FlexLayout, Locale, PropertyFocus};

/// The direction segments, in the design's order.
const DIRECTIONS: [(FlexLayout, Icon); 4] = [
    (FlexLayout::Free, Icon::Square),
    (FlexLayout::Horizontal, Icon::ArrowRight),
    (FlexLayout::Vertical, Icon::ArrowDown),
    (FlexLayout::Grid, Icon::LayoutGrid),
];

/// How a text node grows, in the segments' order.
const GROWTHS: [(TextGrowthValue, &str); 3] = [
    (TextGrowthValue::Auto, "textLayout.autoWidth"),
    (TextGrowthValue::FixedWidth, "textLayout.autoHeight"),
    (TextGrowthValue::FixedWidthHeight, "textLayout.fixed"),
];
const GROWTH_FONT: f32 = 11.0;

/// The right end of a size field that opens the sizing menu.
const MODE_W: f32 = 46.0;
const MODE_FONT: f32 = 11.0;

/// Inside the alignment grid's box.
const ALIGN_PAD: f32 = 6.0;
const DOT: f32 = 3.0;
const DOT_ACTIVE_W: f32 = 10.0;

/// Which controls the section shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LayoutShape {
    pub size: bool,
    /// W and H are shown, not edited.
    pub size_read_only: bool,
    pub growth: bool,
    pub flex: bool,
    pub mode: FlexLayout,
    pub justify: LayoutJustifyValue,
    pub wrap: bool,
    pub clip: bool,
}

impl LayoutShape {
    pub(crate) fn of(visible: &VisibleSections) -> Self {
        Self {
            size: visible.size_options,
            size_read_only: visible.size_read_only,
            growth: visible.text,
            flex: visible.flex_layout,
            mode: visible.flex_layout_mode,
            justify: visible.layout_justify,
            wrap: visible.layout_wrap,
            clip: visible.clip_content,
        }
    }

    fn is_empty(&self) -> bool {
        !(self.size || self.growth || self.flex)
    }

    /// The node lays out its children.
    pub(crate) fn arranges(&self) -> bool {
        self.flex && self.mode != FlexLayout::Free
    }

    /// The sliders button has something behind it.
    fn has_menu(&self) -> bool {
        self.arranges() || self.clip
    }
}

/// The section's controls.
struct LayoutRects {
    size: Option<[Rect; 2]>,
    growth: Option<Rect>,
    direction: Option<Rect>,
    /// The alignment grid, Gap and Pad.
    arrange: Option<[Rect; 3]>,
    /// The row gap and the grid's tracks.
    extra: [Option<(PropertyFocus, Rect)>; 3],
    /// Under the last row.
    bottom: f32,
}

fn rects(shape: LayoutShape, x: f32, top: f32, width: f32) -> LayoutRects {
    let mut y = top + section_header_height();
    let mut last_gap = 0.0;
    let mut row = |height: f32, gap: f32| {
        let at = y;
        y += height + gap;
        last_gap = gap;
        at
    };
    let one = input_height();
    let (field_h, field_gap) = (field_row_height(), field_row_gap());
    let size = shape
        .size
        .then(|| row_columns(x, row(field_h, field_gap), width).map(field_box));
    let growth = shape
        .growth
        .then(|| row_full(x, row(one, field_gap), width));
    let direction = shape.flex.then(|| row_full(x, row(one, field_gap), width));
    let arrange = shape.arranges().then(|| {
        // The grid is a square as tall as the two fields beside it.
        let side = field_h * 2.0 + field_gap;
        let y = row(side, field_gap);
        let grid = Rect::xywh(x + pad_x(), y, side, side);
        let left = x + pad_x() + side + column_gap();
        let field_w = (x + width - pad_x() - left).max(0.0);
        [
            grid,
            field_box(Rect::xywh(left, y, field_w, field_h)),
            field_box(Rect::xywh(left, y + field_h + field_gap, field_w, field_h)),
        ]
    });
    let extra = match shape.mode {
        FlexLayout::Horizontal if shape.arranges() && shape.wrap => {
            let gap = field_box(row_full(x, row(field_h, field_gap), width));
            [Some((PropertyFocus::LayoutRowGap, gap)), None, None]
        }
        FlexLayout::Grid if shape.arranges() => {
            let columns = field_box(row_full(x, row(field_h, field_gap), width));
            let [rows, gap] = row_columns(x, row(field_h, field_gap), width).map(field_box);
            [
                Some((PropertyFocus::GridColumns, columns)),
                Some((PropertyFocus::GridRows, rows)),
                Some((PropertyFocus::LayoutRowGap, gap)),
            ]
        }
        _ => [None; 3],
    };
    LayoutRects {
        size,
        growth,
        direction,
        arrange,
        extra,
        bottom: y - last_gap,
    }
}

/// Full height, up to the next section's top; 0 when there is nothing to
/// show.
pub(crate) fn section_height(shape: LayoutShape) -> f32 {
    if shape.is_empty() {
        return 0.0;
    }
    rects(shape, 0.0, 0.0, 0.0).bottom + section_bottom() + section_gap()
}

/// The part of a size field that opens the sizing menu.
fn mode_rect(size_field: Rect) -> Rect {
    let w = MODE_W.min(size_field.size.x);
    Rect::xywh(
        size_field.origin.x + size_field.size.x - w,
        size_field.origin.y,
        w,
        size_field.size.y,
    )
}

fn menu_button_rect(x: f32, top: f32, width: f32) -> Rect {
    section_button_rect(x, top, width, 0)
}

/// The open menu's box for the section at `top`.
pub(crate) fn menu_rect(shape: LayoutShape, x: f32, top: f32, width: f32) -> Option<Rect> {
    shape
        .has_menu()
        .then(|| menu::menu_rect(shape, menu_button_rect(x, top, width), width))
}

pub(crate) fn is_space(justify: LayoutJustifyValue) -> bool {
    matches!(
        justify,
        LayoutJustifyValue::SpaceBetween | LayoutJustifyValue::SpaceAround
    )
}

pub(crate) fn push_input_rects(
    out: &mut Vec<(PropertyFocus, Rect)>,
    shape: LayoutShape,
    x: f32,
    top: f32,
    width: f32,
) {
    if shape.is_empty() {
        return;
    }
    let r = rects(shape, x, top, width);
    if let Some([w, h]) = r.size.filter(|_| !shape.size_read_only) {
        out.push((PropertyFocus::SizeW, w));
        out.push((PropertyFocus::SizeH, h));
    }
    if let Some([_, gap, pad]) = r.arrange {
        // Space between / around set the gap themselves, so it takes no
        // number (it reads "Auto").
        if !is_space(shape.justify) {
            out.push((PropertyFocus::LayoutGap, gap));
        }
        out.push((PropertyFocus::Padding, pad));
    }
    out.extend(r.extra.into_iter().flatten());
}

/// The section's buttons; `modes` is off for a multi-selection, whose sizes
/// have no single mode.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_action_rects(
    out: &mut Vec<(PropertyPanelAction, Rect)>,
    shape: LayoutShape,
    modes: bool,
    x: f32,
    top: f32,
    width: f32,
) {
    if shape.is_empty() {
        return;
    }
    let r = rects(shape, x, top, width);
    if let Some([w, h]) = r.size.filter(|_| modes) {
        for (width, rect) in [(true, w), (false, h)] {
            let target = InteractionMenuTarget::Sizing { width };
            let open = PropertyPanelAction::ToggleInteractionMenu(target);
            out.push((open, mode_rect(rect)));
        }
    }
    if let Some(growth) = r.growth {
        let cells = segment_rects(growth, GROWTHS.len());
        out.extend(
            GROWTHS
                .iter()
                .zip(cells)
                .map(|((value, _), rect)| (PropertyPanelAction::SetTextGrowth(*value), rect)),
        );
    }
    if let Some(direction) = r.direction {
        let cells = segment_rects(direction, DIRECTIONS.len());
        out.extend(
            DIRECTIONS
                .iter()
                .zip(cells)
                .map(|((mode, _), rect)| (PropertyPanelAction::SetFlexLayout(*mode), rect)),
        );
    }
    if let Some([grid, ..]) = r.arrange {
        for row in 0..3 {
            for col in 0..3 {
                let (justify, align) = cell_alignment(shape.mode, row, col);
                let action = if is_space(shape.justify) {
                    PropertyPanelAction::SetLayoutAlign(align)
                } else {
                    PropertyPanelAction::SetLayoutAlignment { justify, align }
                };
                out.push((action, cell_rect(grid, row, col)));
            }
        }
    }
    if shape.has_menu() {
        let button = menu_button_rect(x, top, width);
        out.push((PropertyPanelAction::ToggleLayoutAlignPopover, button));
    }
}

/// The open menu's rows; pushed after every section, so they win over the
/// ones the menu covers.
pub(crate) fn push_menu_rects(
    out: &mut Vec<(PropertyPanelAction, Rect)>,
    shape: LayoutShape,
    x: f32,
    top: f32,
    width: f32,
) {
    if let Some(menu) = menu_rect(shape, x, top, width) {
        menu::push_action_rects(out, shape, menu);
    }
}

/// Cell of the alignment grid, a third of its box: the box's own padding
/// belongs to the outer cells, so no press inside it is lost.
fn cell_rect(grid: Rect, row: usize, col: usize) -> Rect {
    let w = grid.size.x / 3.0;
    let h = grid.size.y / 3.0;
    Rect::xywh(
        grid.origin.x + col as f32 * w,
        grid.origin.y + row as f32 * h,
        w,
        h,
    )
}

/// The (justify, align) pair a cell stands for: rows follow the main axis
/// in a vertical layout, columns in a horizontal one.
fn cell_alignment(
    active: FlexLayout,
    row: usize,
    col: usize,
) -> (LayoutJustifyValue, LayoutAlignValue) {
    let justify = |i: usize| match i {
        0 => LayoutJustifyValue::Start,
        1 => LayoutJustifyValue::Center,
        _ => LayoutJustifyValue::End,
    };
    let align = |i: usize| match i {
        0 => LayoutAlignValue::Start,
        1 => LayoutAlignValue::Center,
        _ => LayoutAlignValue::End,
    };
    if active == FlexLayout::Vertical {
        (justify(row), align(col))
    } else {
        (justify(col), align(row))
    }
}

/// Paint the section; `modes` as in [`push_action_rects`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    edit: &EditContext<'_>,
    labels: &PropertyLabels,
    locale: Locale,
    shape: LayoutShape,
    modes: bool,
    x: f32,
    top: f32,
    width: f32,
) -> f32 {
    if shape.is_empty() {
        return top;
    }
    paint_section_label(cx, theme, labels.layout, x, top, width);
    let r = rects(shape, x, top, width);
    if shape.has_menu() {
        // Lit while something behind it is not at its default.
        let used = snapshot.size_clip_content
            || (shape.arranges() && (is_space(shape.justify) || shape.wrap));
        let button = menu_button_rect(x, top, width);
        paint_toggle(cx, theme, button, Icon::SlidersHorizontal, 13.0, used);
    }
    if let Some([w, h]) = r.size {
        let (w_mode, h_mode) = (snapshot.sizing_mode(true), snapshot.sizing_mode(false));
        // Above its field a label is spelled out.
        let above = crate::widgets::chrome_density::metrics().field_label_height > 0.0;
        let name = |short, key| {
            if above {
                de_i18n::translate(locale, key)
            } else {
                short
            }
        };
        let (w_name, h_name) = (name("W", "motion.width"), name("H", "motion.height"));
        for (focus, rect, label, value, mode) in [
            (PropertyFocus::SizeW, w, w_name, snapshot.width, w_mode),
            (PropertyFocus::SizeH, h, h_name, snapshot.height, h_mode),
        ] {
            if shape.size_read_only {
                let quiet = Theme {
                    foreground: theme.muted_foreground,
                    ..*theme
                };
                let field = Field {
                    rect,
                    lead: Lead::Above(label),
                    value: &value.to_string(),
                    unit: None,
                    tail: 0.0,
                };
                field::paint_field(cx, &quiet, field, Default::default());
                continue;
            }
            let mode = modes.then(|| labels.sizing_mode(mode));
            paint_size_field(cx, theme, edit, focus, rect, label, value, mode);
        }
    }
    if let (Some(rect), Some(text)) = (r.growth, snapshot.text.as_ref()) {
        let names = GROWTHS.map(|(_, key)| de_i18n::translate(locale, key));
        let active = GROWTHS.iter().position(|(value, _)| *value == text.growth);
        paint_segment_row(cx, theme, rect, &names, active, GROWTH_FONT);
    }
    if let Some(rect) = r.direction {
        let icons = DIRECTIONS.iter().map(|(_, icon)| *icon);
        let active = DIRECTIONS.iter().position(|(mode, _)| *mode == shape.mode);
        paint_icon_segments(cx, theme, rect, icons, active);
    }
    if let Some([grid, gap, pad]) = r.arrange {
        paint_alignment_grid(cx, theme, snapshot, grid);
        let gap_label = de_i18n::translate(locale, "layout.gap");
        if is_space(shape.justify) {
            let auto = Field {
                rect: gap,
                lead: Lead::Above(gap_label),
                value: de_i18n::translate(locale, "layout.auto"),
                unit: None,
                tail: 0.0,
            };
            field::paint_field(cx, theme, auto, Default::default());
        } else {
            let value = format_panel_number(snapshot.layout_gap);
            let focus = PropertyFocus::LayoutGap;
            edit.paint_number(cx, theme, focus, gap, gap_label, &value, None);
        }
        let pad_label = de_i18n::translate(locale, "padding.short");
        let value = snapshot.layout_padding.shorthand();
        let focus = PropertyFocus::Padding;
        edit.paint_number(cx, theme, focus, pad, pad_label, &value, None);
    }
    for (focus, rect) in r.extra.into_iter().flatten() {
        let (key, value) = extra_field(focus, snapshot, locale);
        let label = de_i18n::translate(locale, key);
        edit.paint_number(cx, theme, focus, rect, label, &value, None);
    }
    let bottom = r.bottom + section_bottom();
    paint_section_divider(cx, theme, x, bottom, width);
    bottom + section_gap()
}

/// Label key and value of a wrap / grid field. The track fields take the
/// CSS-like list the schema stores (`1fr 1fr 120`, `repeat(2, 1fr) auto`);
/// an empty Rows field means automatic rows.
fn extra_field(
    focus: PropertyFocus,
    snapshot: &NodeSnapshot,
    locale: Locale,
) -> (&'static str, String) {
    let grid = &snapshot.layout_grid;
    match focus {
        PropertyFocus::GridColumns => ("layout.columns", grid.columns.clone()),
        PropertyFocus::GridRows if grid.rows.is_empty() => {
            let auto = de_i18n::translate(locale, "layout.auto");
            ("layout.rows", auto.to_string())
        }
        PropertyFocus::GridRows => ("layout.rows", grid.rows.clone()),
        _ => ("layout.rowGap", format_panel_number(grid.row_gap)),
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_size_field(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    edit: &EditContext<'_>,
    focus: PropertyFocus,
    rect: Rect,
    label: &str,
    value: i32,
    mode: Option<&str>,
) {
    let m = crate::widgets::chrome_density::metrics();
    let value = value.to_string();
    let mut tail = 0.0;
    if let Some(mode) = mode {
        // The number comes first: a long mode name is cut to what is left.
        let label_w = if m.field_label_height > 0.0 {
            0.0
        } else {
            field::width(cx, label, m.input_prefix_size, 500) + m.input_label_gap
        };
        let taken = label_w + field::width(cx, &value, 12.0, 600);
        let room = rect.size.x - m.input_pad * 2.0 - taken - 4.0;
        let room = room.clamp(0.0, MODE_W + 4.0);
        let whole = mode;
        let mode = field::fit(cx, whole, room, MODE_FONT, 600);
        if mode != whole {
            crate::widgets::property_panel_cut_labels::note(rect, whole);
        }
        tail = field::width(cx, &mode, MODE_FONT, 600);
        let field = Field {
            rect,
            lead: Lead::Above(label),
            value: &value,
            unit: None,
            tail: tail + 4.0,
        };
        edit.paint(cx, theme, focus, field);
        let at = Point2D::new(
            rect.origin.x + rect.size.x - m.input_pad - tail,
            jian_widgets::centered_text_baseline_y(rect, MODE_FONT),
        );
        field::paint_run(cx, &mode, at, MODE_FONT, 600, theme.muted_subtle);
    }
    if tail == 0.0 {
        edit.paint_number(cx, theme, focus, rect, label, &value, None);
    }
}

fn paint_alignment_grid(cx: &mut PaintCx<'_>, theme: &Theme, snapshot: &NodeSnapshot, grid: Rect) {
    field::paint_frame(cx, theme, grid, false);
    let space = is_space(snapshot.layout_justify);
    let inner = Rect::xywh(
        grid.origin.x + ALIGN_PAD,
        grid.origin.y + ALIGN_PAD,
        grid.size.x - ALIGN_PAD * 2.0,
        grid.size.y - ALIGN_PAD * 2.0,
    );
    for row in 0..3 {
        for col in 0..3 {
            let (justify, align) = cell_alignment(snapshot.flex_layout, row, col);
            // Spread children have no place along the main axis, so the
            // whole line of their cross alignment is on.
            let active =
                snapshot.layout_align == align && (space || snapshot.layout_justify == justify);
            let (w, color) = if active {
                (DOT_ACTIVE_W, theme.primary)
            } else {
                (DOT, theme.muted_subtle)
            };
            let cell = cell_rect(inner, row, col);
            let dot = Rect::xywh(
                cell.origin.x + (cell.size.x - w) / 2.0,
                cell.origin.y + (cell.size.y - DOT) / 2.0,
                w,
                DOT,
            );
            cx.backend.fill_round_rect(dot, DOT / 2.0, color);
        }
    }
}

/// The sizing menu's rows for one side.
pub(crate) fn sizing_menu_rows(
    labels: &PropertyLabels,
    width: bool,
) -> Vec<(PropertyPanelAction, String)> {
    let [fill, hug] = if width {
        [labels.fill_width, labels.hug_width]
    } else {
        [labels.fill_height, labels.hug_height]
    };
    [
        (SizingMode::Fixed, labels.sizing_fixed),
        (SizingMode::Fill, fill),
        (SizingMode::Hug, hug),
    ]
    .into_iter()
    .map(|(mode, label)| {
        (
            PropertyPanelAction::SetSizing { width, mode },
            label.to_string(),
        )
    })
    .collect()
}
