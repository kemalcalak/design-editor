//! The Stroke section's style rows, under the colour / width rows: the
//! Inside / Center / Outside alignment row (#90), the Cap, Join and Dash
//! rows (#89), then the Start / End rows of an open stroke and the Miter
//! field (#389, `property_panel_stroke_ends`). Add a row here, grow
//! [`stroke_style_rows_height`], and emit its rects from
//! [`push_stroke_style_action_rects`] / [`stroke_style_input_rects`];
//! every y-walk already reads the section height from
//! `property_panel_stroke`.

use crate::layout_scene::SceneStrokeAlign;
use crate::theme::Theme;
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::property_panel::NodeSnapshot;
use crate::widgets::property_panel_action::PropertyPanelAction;
use crate::widgets::property_panel_inputs::{input_height, input_text_baseline, pad_x};
use crate::widgets::property_panel_sections::{EditContext, PropertyLabels};
use crate::widgets::property_panel_segments::{paint_segment_row, segment_rects};
use crate::widgets::property_panel_stroke::StrokeStyleRows;
use crate::widgets::property_panel_stroke_ends as ends;
use crate::widgets::text_metrics;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout};
use de_editor_core::fills::{StrokeDashPreset, StrokeStyleEdit};
use de_editor_core::PropertyFocus;
use jian_ops_schema::style::{StrokeAlign, StrokeCap, StrokeJoin};

/// Gap between the rows above and the first style row.
const STYLE_ROWS_TOP_GAP: f32 = 6.0;
/// Gap between two style rows.
const STYLE_ROW_GAP: f32 = 6.0;
/// Width of the Cap / Join / Dash row label column.
const ROW_LABEL_W: f32 = 48.0;
/// Between a row's label and its control.
pub(crate) const ROW_LABEL_GAP: f32 = 4.0;
pub(crate) const LABEL_FONT_SIZE: f32 = 11.0;

/// Alignment cells, left to right.
pub(crate) const STROKE_ALIGNS: [StrokeAlign; 3] = [
    StrokeAlign::Inside,
    StrokeAlign::Center,
    StrokeAlign::Outside,
];
/// Cap cells, left to right.
pub(crate) const STROKE_CAPS: [StrokeCap; 3] =
    [StrokeCap::None, StrokeCap::Round, StrokeCap::Square];
/// Join cells, left to right.
pub(crate) const STROKE_JOINS: [StrokeJoin; 3] =
    [StrokeJoin::Miter, StrokeJoin::Round, StrokeJoin::Bevel];

/// The labelled rows under the alignment row.
#[derive(Clone, Copy)]
enum StyleRow {
    Cap,
    Join,
    Dash,
}

const STYLE_ROWS: [StyleRow; 3] = [StyleRow::Cap, StyleRow::Join, StyleRow::Dash];

/// Height the style rows add to the Stroke body. The Cap / Join / Dash
/// rows (`styled`) only show once the node has a stroke: they style an
/// existing stroke and nothing else; Start / End and Miter follow
/// [`StrokeStyleRows`].
pub(crate) fn stroke_style_rows_height(rows: StrokeStyleRows) -> f32 {
    let labelled = labelled_rows(rows) as f32;
    STYLE_ROWS_TOP_GAP + input_height() + labelled * (STYLE_ROW_GAP + input_height())
}

/// How many rows follow the alignment row.
fn labelled_rows(rows: StrokeStyleRows) -> usize {
    if !rows.styled {
        return 0;
    }
    STYLE_ROWS.len()
        + if rows.ends { 2 } else { 0 }
        + usize::from(rows.profile)
        + usize::from(rows.miter)
}

/// Row index of the Start row (End follows it), after Cap / Join / Dash.
const START_ROW: usize = 1 + STYLE_ROWS.len();

/// Row index of the Width profile row, under the end rows when they show.
fn profile_row(rows: StrokeStyleRows) -> usize {
    START_ROW + if rows.ends { 2 } else { 0 }
}

/// Row index of the Miter row, under the Width profile row when it shows.
fn miter_row(rows: StrokeStyleRows) -> usize {
    profile_row(rows) + usize::from(rows.profile)
}

/// Row `index` (0 = alignment), given the y where the style rows start.
fn row_rect(x: f32, top: f32, width: f32, index: usize) -> Rect {
    Rect::xywh(
        x + pad_x(),
        top + STYLE_ROWS_TOP_GAP + index as f32 * (input_height() + STYLE_ROW_GAP),
        width - pad_x() * 2.0,
        input_height(),
    )
}

/// The segmented part of a labelled row (right of its label).
fn labelled_segments_rect(row: Rect) -> Rect {
    Rect::xywh(
        row.origin.x + ROW_LABEL_W,
        row.origin.y,
        (row.size.x - ROW_LABEL_W).max(0.0),
        row.size.y,
    )
}

fn row_edits(row: StyleRow) -> [StrokeStyleEdit; 3] {
    match row {
        StyleRow::Cap => STROKE_CAPS.map(StrokeStyleEdit::Cap),
        StyleRow::Join => STROKE_JOINS.map(StrokeStyleEdit::Join),
        StyleRow::Dash => StrokeDashPreset::ALL.map(StrokeStyleEdit::Dash),
    }
}

/// A row's label and its cells' labels, in [`row_edits`] order.
fn row_labels(row: StyleRow, labels: &PropertyLabels) -> (&'static str, [&'static str; 3]) {
    match row {
        StyleRow::Cap => (
            labels.stroke_cap,
            [
                labels.stroke_cap_none,
                labels.stroke_round,
                labels.stroke_cap_square,
            ],
        ),
        StyleRow::Join => (
            labels.stroke_join,
            [
                labels.stroke_join_miter,
                labels.stroke_round,
                labels.stroke_join_bevel,
            ],
        ),
        StyleRow::Dash => (
            labels.stroke_dash,
            [
                labels.stroke_dash_solid,
                labels.stroke_dash_dashed,
                labels.stroke_dash_dotted,
            ],
        ),
    }
}

/// The whole label of the cell that applies `edit`: three cells share what
/// the row's label leaves, which cuts the longer translations.
pub(crate) fn cell_label(edit: &StrokeStyleEdit, labels: &PropertyLabels) -> Option<&'static str> {
    STYLE_ROWS.into_iter().find_map(|row| {
        let index = row_edits(row).iter().position(|cell| cell == edit)?;
        Some(row_labels(row, labels).1[index])
    })
}

pub(crate) fn push_stroke_style_action_rects(
    out: &mut Vec<(PropertyPanelAction, Rect)>,
    x: f32,
    top: f32,
    width: f32,
    rows: StrokeStyleRows,
) {
    let cells = segment_rects(row_rect(x, top, width, 0), STROKE_ALIGNS.len());
    for (align, cell) in STROKE_ALIGNS.iter().zip(cells) {
        out.push((PropertyPanelAction::SetStrokeAlign(align.clone()), cell));
    }
    if !rows.styled {
        return;
    }
    for (i, row) in STYLE_ROWS.into_iter().enumerate() {
        let edits = row_edits(row);
        let segments = labelled_segments_rect(row_rect(x, top, width, i + 1));
        let cells = segment_rects(segments, edits.len());
        for (edit, cell) in edits.into_iter().zip(cells) {
            out.push((PropertyPanelAction::SetStrokeStyle(edit), cell));
        }
    }
    if rows.ends {
        ends::push_end_action_rects(
            out,
            row_rect(x, top, width, START_ROW),
            row_rect(x, top, width, START_ROW + 1),
        );
    }
    if rows.profile {
        ends::push_profile_action_rect(out, row_rect(x, top, width, profile_row(rows)));
    }
}

/// The Miter field's rect while it shows (#389).
pub(crate) fn stroke_style_input_rects(
    x: f32,
    top: f32,
    width: f32,
    rows: StrokeStyleRows,
) -> Vec<(PropertyFocus, Rect)> {
    if !(rows.styled && rows.miter) {
        return Vec::new();
    }
    vec![(
        PropertyFocus::StrokeMiterLimit,
        ends::miter_input_rect(row_rect(x, top, width, miter_row(rows))),
    )]
}

/// Where the style rows sit: the section's left edge, the first row's
/// top and the row width.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StyleRowsAt {
    pub x: f32,
    pub top: f32,
    pub width: f32,
}

/// Paint the style rows. A node without a stroke shows no active cell:
/// the style only applies once a stroke exists.
pub(crate) fn paint_stroke_style_rows(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    labels: &PropertyLabels,
    snapshot: &NodeSnapshot,
    edit: &EditContext<'_>,
    at: StyleRowsAt,
) {
    let StyleRowsAt { x, top, width } = at;
    let active = snapshot.stroke.as_ref().and_then(|stroke| {
        let align = match stroke.align {
            SceneStrokeAlign::Inside => StrokeAlign::Inside,
            SceneStrokeAlign::Center => StrokeAlign::Center,
            SceneStrokeAlign::Outside => StrokeAlign::Outside,
        };
        STROKE_ALIGNS.iter().position(|a| *a == align)
    });
    paint_segment_row(
        cx,
        theme,
        row_rect(x, top, width, 0),
        &[
            labels.stroke_inside,
            labels.stroke_center,
            labels.stroke_outside,
        ],
        active,
        LABEL_FONT_SIZE,
    );
    let Some(style) = snapshot.stroke.as_ref().and(snapshot.stroke_style.as_ref()) else {
        // No stroke yet: only the alignment row shows.
        return;
    };
    for (i, row) in STYLE_ROWS.into_iter().enumerate() {
        let (label, cells) = row_labels(row, labels);
        let active = match row {
            StyleRow::Cap => STROKE_CAPS.iter().position(|c| *c == style.cap),
            StyleRow::Join => STROKE_JOINS.iter().position(|j| *j == style.join),
            StyleRow::Dash => style
                .dash
                .and_then(|d| StrokeDashPreset::ALL.iter().position(|p| *p == d)),
        };
        let row_rect = row_rect(x, top, width, i + 1);
        paint_row_label(cx, theme, label, row_rect, ROW_LABEL_W);
        paint_segment_row(
            cx,
            theme,
            labelled_segments_rect(row_rect),
            &cells,
            active,
            LABEL_FONT_SIZE,
        );
    }
    let rows = StrokeStyleRows::of(snapshot);
    if rows.ends {
        ends::paint_end_rows(
            cx,
            theme,
            labels,
            snapshot,
            row_rect(x, top, width, START_ROW),
            row_rect(x, top, width, START_ROW + 1),
        );
    }
    if rows.profile {
        ends::paint_profile_row(
            cx,
            theme,
            labels,
            snapshot,
            row_rect(x, top, width, profile_row(rows)),
        );
    }
    if rows.miter {
        let row = row_rect(x, top, width, miter_row(rows));
        ends::paint_miter_row(cx, theme, labels, snapshot, edit, row);
    }
}

/// A row's muted label, fitted into its `label_w` column.
pub(crate) fn paint_row_label(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    label: &str,
    row: Rect,
    label_w: f32,
) {
    let fitted = LabelWidths::measuring(cx.backend).fit_chrome(
        label,
        label_w - ROW_LABEL_GAP,
        LABEL_FONT_SIZE,
    );
    if *fitted != *label {
        let area = Rect::xywh(row.origin.x, row.origin.y, label_w, row.size.y);
        crate::widgets::property_panel_cut_labels::note(area, label);
    }
    let layout = TextLayout::single_run(
        &fitted,
        text_metrics::CHROME_FONT_FAMILY,
        LABEL_FONT_SIZE,
        theme.muted_foreground.to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend.draw_text(
        &layout,
        Point2D::new(row.origin.x, row.origin.y + input_text_baseline()),
    );
}
