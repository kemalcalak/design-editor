//! The property panel's segmented rows (#402): one filled track, the cell
//! on show raised. The painted cells match the even split the action
//! walkers hit-test ([`segment_rects`]).

use crate::theme::Theme;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel_field as field;
use crate::widgets::property_panel_inputs::input_radius;
use crate::widgets::PaintCx;
use crate::{Color, Point2D, Rect};

/// From the track's edge to a cell's fill, and between two fills.
const TRACK_PAD: f32 = 2.0;
/// Horizontal breathing room kept inside each cell.
const CELL_INSET: f32 = 4.0;
const ICON: f32 = 14.0;
const WEIGHT: u16 = 600;

/// What a cell shows.
#[derive(Clone, Copy)]
pub(crate) enum Segment<'a> {
    Label(&'a str),
    Icon(Icon),
}

/// The fill of the cell on show: lighter than the track in both themes.
fn raised(theme: &Theme) -> Color {
    if theme.background.r > 0.5 {
        theme.popover
    } else {
        theme.input
    }
}

/// `count` equal cells across `rect`, left to right.
pub(crate) fn segment_rects(rect: Rect, count: usize) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let cell_w = rect.size.x / count as f32;
    (0..count)
        .map(|i| Rect {
            origin: Point2D::new(rect.origin.x + i as f32 * cell_w, rect.origin.y),
            size: Point2D::new(cell_w, rect.size.y),
        })
        .collect()
}

/// Paint a row of labels. `active` is the raised cell, `None` for a value
/// no cell represents (a custom shader, say). A label that would spill into
/// the neighbouring cell is cut with an ellipsis.
pub(crate) fn paint_segment_row(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    labels: &[&str],
    active: Option<usize>,
    font_size: f32,
) {
    let cells = labels.iter().map(|label| Segment::Label(label));
    paint_segments(cx, theme, rect, cells, active, font_size);
}

/// [`paint_segment_row`] for icons.
pub(crate) fn paint_icon_segments(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    icons: impl ExactSizeIterator<Item = Icon>,
    active: Option<usize>,
) {
    paint_segments(cx, theme, rect, icons.map(Segment::Icon), active, 0.0);
}

fn paint_segments<'a>(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    cells: impl ExactSizeIterator<Item = Segment<'a>>,
    active: Option<usize>,
    font_size: f32,
) {
    if cells.len() == 0 {
        return;
    }
    field::paint_frame(cx, theme, rect, false);
    let cell_w = rect.size.x / cells.len() as f32;
    let last = cells.len() - 1;
    for (i, cell) in cells.enumerate() {
        // The outer cells keep the whole pad to the track's edge, the inner
        // ones share it with their neighbour.
        let left = if i == 0 { TRACK_PAD } else { TRACK_PAD / 2.0 };
        let right = if i == last {
            TRACK_PAD
        } else {
            TRACK_PAD / 2.0
        };
        let fill = Rect::xywh(
            rect.origin.x + i as f32 * cell_w + left,
            rect.origin.y + TRACK_PAD,
            cell_w - left - right,
            rect.size.y - TRACK_PAD * 2.0,
        );
        let color = if active == Some(i) {
            cx.backend
                .fill_round_rect(fill, input_radius() - TRACK_PAD, raised(theme));
            theme.foreground
        } else {
            theme.muted_foreground
        };
        match cell {
            Segment::Label(label) => {
                let room = (fill.size.x - CELL_INSET * 2.0).max(0.0);
                let whole = label;
                let label = field::fit(cx, whole, room, font_size, WEIGHT);
                if label != whole {
                    crate::widgets::property_panel_cut_labels::note(fill, whole);
                }
                let w = field::width(cx, &label, font_size, WEIGHT);
                let at = Point2D::new(
                    fill.origin.x + (fill.size.x - w) / 2.0,
                    jian_widgets::centered_text_baseline_y(fill, font_size),
                );
                field::paint_run(cx, &label, at, font_size, WEIGHT, color);
            }
            Segment::Icon(icon) => {
                let at = Point2D::new(
                    fill.origin.x + (fill.size.x - ICON) / 2.0,
                    fill.origin.y + (fill.size.y - ICON) / 2.0,
                );
                draw_icon(cx.backend, icon, at, ICON, color, 1.4);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_rects_split_the_row_evenly() {
        let rects = segment_rects(Rect::xywh(10.0, 20.0, 90.0, 26.0), 3);
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].origin.x, 10.0);
        assert_eq!(rects[1].origin.x, 40.0);
        assert_eq!(rects[2].size.x, 30.0);
        assert!(segment_rects(Rect::xywh(0.0, 0.0, 10.0, 10.0), 0).is_empty());
    }
}
