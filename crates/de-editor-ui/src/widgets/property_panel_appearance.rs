//! The Appearance section (#402): opacity, corner radius and the one or two
//! numbers a shape has of its own (sides, a star's inner radius, an
//! ellipse's arc), two fields to a row.
//!
//! The title carries the per-corner toggle, which unfolds TL | TR | BL | BR,
//! and a "more" button for corner smoothing, blend and mask. A node that
//! uses one of those shows the rows by itself, so nothing on it is hidden.
//! [`rects`] is the one layout paint and both walkers read.

use crate::theme::Theme;
use crate::util::format_panel_number as format_number;
use crate::widgets::icons::Icon;
use crate::widgets::property_panel_action::{CompositingTarget, PropertyPanelAction};
use crate::widgets::property_panel_corner::{self as corner, CORNERS};
use crate::widgets::property_panel_corner_smoothing as smoothing;
use crate::widgets::property_panel_inputs::{
    field_box, field_row_gap, field_row_height, input_height, paint_section_divider,
    paint_section_label, row_columns, row_full, section_bottom, section_button_rect, section_gap,
    section_header_height, ROW_GAP,
};
use crate::widgets::property_panel_position::paint_toggle;
use crate::widgets::property_panel_sections::{EditContext, PropertyLabels};
use crate::widgets::property_panel_snapshot::NodeSnapshot;
use crate::widgets::property_panel_visibility::VisibleSections;
use crate::widgets::PaintCx;
use crate::Rect;
use de_editor_core::PropertyFocus;

struct AppearanceRects {
    /// Every number field, in reading order.
    fields: Vec<(PropertyFocus, Rect)>,
    per_corner: Option<Rect>,
    more: Option<Rect>,
    smoothing: Option<smoothing::SmoothingRowRects>,
    /// Blend, then mask.
    compositing: Option<[Rect; 2]>,
    /// Under the last row.
    bottom: f32,
}

fn rects(visible: &VisibleSections, x: f32, top: f32, width: f32) -> AppearanceRects {
    let mut y = top + section_header_height();
    let mut row = |height: f32, gap: f32| {
        let at = y;
        y += height + gap;
        at
    };
    let (field_h, field_gap) = (field_row_height(), field_row_gap());
    let mut fields = Vec::with_capacity(8);
    let flowed = [
        (true, PropertyFocus::Opacity),
        (visible.corner_radius, PropertyFocus::PositionR),
        (visible.polygon_sides, PropertyFocus::PolygonSides),
        (visible.star_inner, PropertyFocus::StarInnerRadius),
    ];
    let shown = flowed
        .into_iter()
        .filter_map(|(on, focus)| on.then_some(focus));
    let mut columns = [Rect::ZERO; 2];
    for (i, focus) in shown.enumerate() {
        if i % 2 == 0 {
            columns = row_columns(x, row(field_h, field_gap), width).map(field_box);
        }
        fields.push((focus, columns[i % 2]));
    }
    if visible.corner_grid_expanded() {
        for pair in CORNERS.chunks(2) {
            let columns = row_columns(x, row(field_h, field_gap), width).map(field_box);
            fields.extend(pair.iter().map(|(focus, _)| *focus).zip(columns));
        }
    }
    if visible.ellipse_arc {
        let line = field_box(row_full(x, row(field_h, field_gap), width));
        let w = (line.size.x - ROW_GAP * 2.0) / 3.0;
        for (i, focus) in [
            PropertyFocus::EllipseStart,
            PropertyFocus::EllipseSweep,
            PropertyFocus::EllipseInnerRadius,
        ]
        .into_iter()
        .enumerate()
        {
            let left = line.origin.x + i as f32 * (w + ROW_GAP);
            fields.push((focus, Rect::xywh(left, line.origin.y, w, line.size.y)));
        }
    }
    let smoothing = visible
        .corner_smoothing_row()
        .then(|| smoothing::row_rects(x, row(input_height(), ROW_GAP), width));
    if let Some(row) = smoothing {
        fields.push((PropertyFocus::CornerSmoothing, row.value));
    }
    let compositing = (visible.compositing && visible.appearance_more)
        .then(|| std::array::from_fn(|_| row_full(x, row(input_height(), ROW_GAP), width)));
    // The space under the last row belongs to no row.
    let last_gap = if smoothing.is_some() || compositing.is_some() {
        ROW_GAP
    } else {
        field_gap
    };
    let more_button = visible.compositing && visible.appearance_more_button;
    AppearanceRects {
        fields,
        more: more_button.then(|| section_button_rect(x, top, width, 0)),
        per_corner: visible
            .corner_per_corner
            .then(|| section_button_rect(x, top, width, more_button as usize)),
        smoothing,
        compositing,
        bottom: y - last_gap,
    }
}

/// Full height, up to the next section's top; 0 when it is hidden.
pub(crate) fn section_height(visible: &VisibleSections) -> f32 {
    if !visible.opacity {
        return 0.0;
    }
    rects(visible, 0.0, 0.0, 0.0).bottom + section_bottom() + section_gap()
}

pub(crate) fn push_input_rects(
    out: &mut Vec<(PropertyFocus, Rect)>,
    visible: &VisibleSections,
    x: f32,
    top: f32,
    width: f32,
) {
    if visible.opacity {
        out.append(&mut rects(visible, x, top, width).fields);
    }
}

pub(crate) fn push_action_rects(
    out: &mut Vec<(PropertyPanelAction, Rect)>,
    visible: &VisibleSections,
    x: f32,
    top: f32,
    width: f32,
) {
    if !visible.opacity {
        return;
    }
    let r = rects(visible, x, top, width);
    if let Some(rect) = r.per_corner {
        out.push((PropertyPanelAction::ToggleCornerExpand, rect));
    }
    if let Some(rect) = r.more {
        out.push((PropertyPanelAction::ToggleAppearanceMore, rect));
    }
    if let Some(row) = r.smoothing {
        // The press value comes from the pointer (`hit.rs`).
        out.push((PropertyPanelAction::SetCornerSmoothing(0.0), row.slider));
    }
    if let Some([blend, mask]) = r.compositing {
        for (target, rect) in [
            (CompositingTarget::NodeBlend, blend),
            (CompositingTarget::NodeMask, mask),
        ] {
            out.push((PropertyPanelAction::ToggleCompositingPicker(target), rect));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    visible: &VisibleSections,
    labels: &PropertyLabels,
    edit: &EditContext<'_>,
    locale: de_editor_core::Locale,
    x: f32,
    top: f32,
    width: f32,
) -> f32 {
    paint_section_label(cx, theme, labels.appearance, x, top, width);
    let r = rects(visible, x, top, width);
    if let Some(rect) = r.per_corner {
        let open = visible.corner_expand;
        paint_toggle(cx, theme, rect, Icon::SquareRoundCorner, 13.0, open);
    }
    if let Some(rect) = r.more {
        let open = visible.appearance_more;
        paint_toggle(cx, theme, rect, Icon::SlidersHorizontal, 13.0, open);
    }
    for (focus, rect) in &r.fields {
        // Painted with its slider below.
        if *focus == PropertyFocus::CornerSmoothing {
            continue;
        }
        let Some((label, value, unit)) = field_text(*focus, snapshot, labels) else {
            continue;
        };
        edit.paint_number(cx, theme, *focus, *rect, label, &value, unit);
    }
    if let (Some(row), Some(value)) = (r.smoothing, snapshot.corner_smoothing) {
        smoothing::paint(cx, theme, labels.corner_smoothing, value, edit, row);
    }
    if let Some(rects) = r.compositing {
        crate::widgets::property_panel_compositing::paint_node_triggers(
            cx, theme, snapshot, locale, rects,
        );
    }
    let bottom = r.bottom + section_bottom();
    paint_section_divider(cx, theme, x, bottom, width);
    bottom + section_gap()
}

/// Label, value and unit of one field.
fn field_text(
    focus: PropertyFocus,
    snapshot: &NodeSnapshot,
    labels: &PropertyLabels,
) -> Option<(&'static str, String, Option<&'static str>)> {
    let arc = snapshot.ellipse_arc;
    let whole = |value: f32| format!("{}", value.round() as i32);
    Some(match focus {
        PropertyFocus::Opacity => (
            labels.opacity,
            format_number(snapshot.opacity_percent),
            Some("%"),
        ),
        PropertyFocus::PositionR => {
            let value = if corner::radii_are_uniform(snapshot.corner_radii) {
                whole(snapshot.corner_radius)
            } else {
                labels.mixed.to_string()
            };
            (labels.radius, value, None)
        }
        PropertyFocus::PolygonSides => {
            let label = if snapshot.star_inner_percent.is_some() {
                labels.star_points
            } else {
                labels.polygon_sides
            };
            (label, snapshot.polygon_sides?.to_string(), None)
        }
        PropertyFocus::StarInnerRadius => (
            labels.star_inner_radius,
            format_number(snapshot.star_inner_percent?),
            Some("%"),
        ),
        PropertyFocus::EllipseStart => (
            labels.ellipse_start,
            format_number(arc?.start_deg),
            Some("°"),
        ),
        PropertyFocus::EllipseSweep => (
            labels.ellipse_sweep,
            format_number(arc?.sweep_deg),
            Some("°"),
        ),
        PropertyFocus::EllipseInnerRadius => (
            labels.ellipse_inner_radius,
            format_number(arc?.inner_percent),
            Some("%"),
        ),
        _ => {
            let (_, name) = CORNERS.into_iter().find(|(corner, _)| *corner == focus)?;
            let radius = corner::value_for_focus(snapshot.corner_radii, focus)?;
            (name, whole(radius), None)
        }
    })
}
