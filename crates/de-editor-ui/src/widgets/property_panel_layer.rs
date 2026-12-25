//! Layer-section paint for the right property panel.

use crate::theme::Theme;
use crate::util::format_panel_number as format_number;
use crate::widgets::property_panel_inputs::{
    input_height, input_radius, pad_x, paint_section_divider, paint_section_label, SECTION_GAP,
};
use crate::widgets::property_panel_sections::{EditContext, PropertyLabels};
use crate::widgets::property_panel_snapshot::{EllipseArcSummary, NodeSnapshot};
use crate::widgets::text_metrics;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout};
use de_editor_core::PropertyFocus;

#[allow(clippy::too_many_arguments)]
pub fn paint_layer_section(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    labels: &PropertyLabels,
    edit: &EditContext<'_>,
    show_compositing: bool,
    locale: de_editor_core::Locale,
    x: f32,
    y: f32,
    width: f32,
) -> f32 {
    let mut y = paint_section_label(cx, theme, labels.layer, x, y, width);
    let usable_w = width - pad_x() * 2.0;
    let half_w = (usable_w - 8.0) / 2.0;
    let opacity_rect = Rect {
        origin: Point2D::new(x + pad_x(), y),
        size: Point2D::new(opacity_input_width(width), input_height()),
    };
    let opacity_value = format_number(snapshot.opacity_percent);
    paint_labeled_input(
        cx,
        theme,
        edit,
        opacity_rect,
        labels.opacity,
        PropertyFocus::Opacity,
        &opacity_value,
        Some("%"),
    );

    if let Some(sides) = snapshot.polygon_sides {
        let sides_rect = Rect {
            origin: Point2D::new(x + pad_x() + half_w + 8.0, y),
            size: Point2D::new(half_w, input_height()),
        };
        let value = sides.to_string();
        paint_labeled_input(
            cx,
            theme,
            edit,
            sides_rect,
            if snapshot.star_inner_percent.is_some() {
                labels.star_points
            } else {
                labels.polygon_sides
            },
            PropertyFocus::PolygonSides,
            &value,
            None,
        );
    }

    y += input_height();
    if let Some(inner) = snapshot.star_inner_percent {
        y += 6.0;
        let inner_rect = Rect {
            origin: Point2D::new(x + pad_x(), y),
            size: Point2D::new(half_w, input_height()),
        };
        paint_labeled_input(
            cx,
            theme,
            edit,
            inner_rect,
            labels.star_inner_radius,
            PropertyFocus::StarInnerRadius,
            &format_number(inner),
            Some("%"),
        );
        y += input_height();
    }
    if let Some(arc) = snapshot.ellipse_arc {
        y += 6.0;
        paint_ellipse_arc_row(cx, theme, edit, labels, arc, x + pad_x(), y, usable_w);
        y += input_height();
    }

    if show_compositing {
        y += COMPOSITING_ROW_GAP;
        crate::widgets::property_panel_compositing::paint_node_triggers(
            cx, theme, snapshot, locale, x, y, width,
        );
        y += input_height();
    }

    y += 12.0;
    paint_section_divider(cx, theme, x, y, width);
    y + SECTION_GAP
}

/// Opacity takes half the row, leaving room for Polygon Sides.
pub(crate) fn opacity_input_width(panel_width: f32) -> f32 {
    let usable_w = panel_width - pad_x() * 2.0;
    (usable_w - 8.0) / 2.0
}

const COMPOSITING_ROW_GAP: f32 = crate::widgets::property_panel_compositing::COMPOSITING_ROW_GAP;

#[allow(clippy::too_many_arguments)]
fn paint_ellipse_arc_row(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    edit: &EditContext<'_>,
    labels: &PropertyLabels,
    arc: EllipseArcSummary,
    x: f32,
    y: f32,
    width: f32,
) {
    let col_w = (width - 12.0) / 3.0;
    let values = [
        (
            labels.ellipse_start,
            PropertyFocus::EllipseStart,
            format_number(arc.start_deg),
            Some("°"),
        ),
        (
            labels.ellipse_sweep,
            PropertyFocus::EllipseSweep,
            format_number(arc.sweep_deg),
            Some("°"),
        ),
        (
            labels.ellipse_inner_radius,
            PropertyFocus::EllipseInnerRadius,
            format_number(arc.inner_percent),
            Some("%"),
        ),
    ];
    for (i, (label, focus, value, unit)) in values.iter().enumerate() {
        paint_labeled_input(
            cx,
            theme,
            edit,
            Rect {
                origin: Point2D::new(x + i as f32 * (col_w + 6.0), y),
                size: Point2D::new(col_w, input_height()),
            },
            label,
            *focus,
            value,
            *unit,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_labeled_input(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    edit: &EditContext<'_>,
    rect: Rect,
    prefix: &str,
    focus: PropertyFocus,
    fallback: &str,
    suffix: Option<&str>,
) {
    let value = edit.value_for(focus, fallback);
    let focused = edit.focus == Some(focus);
    cx.backend
        .fill_round_rect(rect, input_radius(), theme.muted);
    if focused {
        cx.backend
            .stroke_round_rect(rect, input_radius(), theme.primary, 1.5);
    }
    cx.backend.save();
    cx.backend.clip_rect(rect);

    let baseline_y = rect.origin.y + crate::widgets::property_panel_inputs::input_text_baseline();
    let prefix_x = rect.origin.x + 10.0;
    let prefix_size = crate::widgets::chrome_density::metrics().input_prefix_size;
    // The prefix label yields to the value: it is fitted to whatever is left
    // of the box after the value, its unit and the gaps between them. The
    // value is what the user is reading and editing, so a long localized
    // label ("Deckkraft") must ellipsize rather than push the digits under
    // the clip set above — which shears them with no ellipsis at all.
    let value_w = text_metrics::measure_chrome(cx.backend, value, 12.0);
    let suffix_w = suffix.map_or(0.0, |unit| {
        6.0 + text_metrics::measure_chrome(cx.backend, unit, 12.0)
    });
    let prefix_budget = (rect.size.x - 10.0 - 8.0 - value_w - suffix_w - 8.0).max(0.0);
    let prefix = text_metrics::fit_chrome(cx.backend, prefix, prefix_budget, prefix_size);
    let prefix_layout = TextLayout::single_run(
        &prefix,
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        prefix_size,
        (theme.muted_foreground).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend
        .draw_text(&prefix_layout, Point2D::new(prefix_x, baseline_y));
    let prefix_w = text_metrics::measure_chrome(cx.backend, &prefix, prefix_size);
    let value_x = prefix_x + prefix_w + 8.0;
    if !edit.paint_input_view_at(
        cx,
        theme,
        focus,
        Rect {
            origin: Point2D::new(value_x, rect.origin.y),
            size: Point2D::new(
                (rect.origin.x + rect.size.x - 18.0 - value_x).max(0.0),
                rect.size.y,
            ),
        },
        12.0,
        0.0,
        baseline_y,
    ) {
        edit.paint_selection_at(
            cx,
            theme,
            focus,
            value,
            value_x,
            baseline_y,
            12.0,
            rect.origin.x + rect.size.x - 8.0,
        );
        let value_layout = TextLayout::single_run(
            value,
            crate::widgets::text_metrics::CHROME_FONT_FAMILY,
            12.0,
            (theme.foreground).to_jian(),
            Point2D::new(0.0, 0.0),
        );
        cx.backend
            .draw_text(&value_layout, Point2D::new(value_x, baseline_y));
        if let Some(pos) = edit.caret_at(focus) {
            let w = text_metrics::measure_chrome(cx.backend, &value[..pos.min(value.len())], 12.0);
            cx.backend.fill_rect(
                Rect {
                    origin: Point2D::new(value_x + w, rect.origin.y + 6.0),
                    size: Point2D::new(1.5, input_height() - 12.0),
                },
                theme.foreground,
            );
        }
    }
    if let Some(unit) = suffix {
        // The unit trails the value, but it is clamped inside the input's
        // right padding: the input is clipped to `rect`, so a wide value
        // would otherwise push the unit under the clip and shear it. Short
        // values — every ordinary case — are unaffected.
        let unit_w = text_metrics::measure_chrome(cx.backend, unit, 12.0);
        let unit_x = (value_x + value_w + 6.0).min(rect.origin.x + rect.size.x - 8.0 - unit_w);
        let unit_layout = TextLayout::single_run(
            unit,
            crate::widgets::text_metrics::CHROME_FONT_FAMILY,
            12.0,
            (theme.muted_foreground).to_jian(),
            Point2D::new(0.0, 0.0),
        );
        cx.backend
            .draw_text(&unit_layout, Point2D::new(unit_x, baseline_y));
    }
    cx.backend.restore();
}
