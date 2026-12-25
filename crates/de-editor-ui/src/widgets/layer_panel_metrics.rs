//! LayerPanel metrics and shared action geometry.
//!
//! Paint, hit testing, scrolling, reveal and drag/drop all consume the same
//! metrics so rows cannot visually drift away from their hit targets.

use crate::{Point2D, Rect};
use de_editor_core::chrome_metrics::ChromeDensity;

/// The panel's sizes for one density. The panel keeps the set it was built
/// with, so every rect its paint, hit-test, scroll and drag resolve comes
/// from the same one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LayerPanelMetrics {
    /// Above the Pages header, and under the last layer row.
    pub edge_pad: f32,
    pub section_header_height: f32,
    /// Between a header and its first row.
    pub header_gap: f32,
    pub page_row_height: f32,
    pub layer_row_height: f32,
    /// Empty space between two rows' fills, inside the row heights above.
    pub row_gap: f32,
    pub row_radius: f32,
    pub header_pad_x: f32,
    pub row_pad_x: f32,
    /// Between the last page row and the Layers header.
    pub section_gap: f32,
    pub header_font: f32,
    pub row_font: f32,
    pub count_font: f32,
    pub icon_size: f32,
    pub chevron_size: f32,
    pub indent_step: f32,
    pub eye_size: f32,
    pub lock_size: f32,
    pub action_target: f32,
    pub pages_max_rows: usize,
}

impl LayerPanelMetrics {
    pub fn of(density: ChromeDensity) -> Self {
        let m = density.metrics();
        let compact = density == ChromeDensity::Compact;
        let pick = |c: f32, l: f32| if compact { c } else { l };
        Self {
            edge_pad: pick(9.0, 8.0),
            section_header_height: m.layer_section_header_height,
            header_gap: pick(4.0, 0.0),
            page_row_height: m.page_row_height,
            layer_row_height: m.layer_row_height,
            row_gap: m.layer_row_gap,
            row_radius: m.layer_row_radius,
            header_pad_x: pick(14.0, 12.0),
            row_pad_x: m.layer_row_pad,
            section_gap: pick(18.0, 8.0),
            header_font: m.layer_section_title_size,
            row_font: m.layer_text_size,
            count_font: m.layer_count_size,
            icon_size: m.layer_icon_size,
            chevron_size: m.layer_chevron_size,
            indent_step: m.layer_indent,
            eye_size: 13.0,
            lock_size: 12.0,
            action_target: pick(20.0, 22.0),
            pages_max_rows: 6,
        }
    }

    /// The fill of the row whose slot starts at `y`, `height` tall.
    pub fn row_rect(&self, panel: Rect, y: f32, height: f32) -> Rect {
        Rect::xywh(
            panel.origin.x + ROW_INSET_X,
            y + (self.row_gap / 2.0).floor(),
            panel.size.x - 2.0 * ROW_INSET_X,
            height - self.row_gap,
        )
    }
}

/// Side of the icon buttons in the section headers.
pub(crate) const HEADER_ICON: f32 = 13.0;
/// From the panel's edge to a header button's box.
const HEADER_BUTTON_INSET: f32 = 10.0;

pub(crate) fn glyph_rect_in(target: Rect, size: f32) -> Rect {
    Rect {
        origin: Point2D::new(
            target.origin.x + (target.size.x - size) / 2.0,
            target.origin.y + (target.size.y - size) / 2.0,
        ),
        size: Point2D::new(size, size),
    }
}

/// The one button at the end of a section header: add a page, find a layer.
pub(crate) fn header_button_target(rect: Rect, header_y: f32, m: LayerPanelMetrics) -> Rect {
    Rect::xywh(
        rect.origin.x + rect.size.x - HEADER_BUTTON_INSET - m.action_target,
        header_y + (m.section_header_height - m.action_target) / 2.0,
        m.action_target,
        m.action_target,
    )
}

/// The delete button of a page row's fill, over its count.
pub(crate) fn delete_page_target(row: Rect, m: LayerPanelMetrics) -> Rect {
    trailing_slot(row, 0, m)
}

/// The `slot`-th square from the row's trailing edge.
fn trailing_slot(row: Rect, slot: u8, m: LayerPanelMetrics) -> Rect {
    let right = row.origin.x + row.size.x - TRAILING_SLOT_INSET - f32::from(slot) * m.action_target;
    Rect::xywh(
        right - m.action_target,
        row.origin.y + (row.size.y - m.action_target) / 2.0,
        m.action_target,
        m.action_target,
    )
}

/// From the panel's right edge to the eye, the first of the two slots.
pub(crate) fn layer_actions_reserve(m: LayerPanelMetrics) -> f32 {
    ROW_INSET_X + TRAILING_SLOT_INSET + 2.0 * m.action_target
}

/// `(eye, lock)` of a layer row. Fixed slots: an icon shown at rest, because
/// the layer is hidden or locked, stays put when the other joins it.
pub(crate) fn layer_action_targets(row: Rect, m: LayerPanelMetrics) -> (Rect, Rect) {
    (trailing_slot(row, 1, m), trailing_slot(row, 0, m))
}

pub(crate) fn collapse_target(
    row: Rect,
    indent: f32,
    horizontal_offset: f32,
    m: LayerPanelMetrics,
) -> Rect {
    Rect::xywh(
        row.origin.x + indent - horizontal_offset + (m.chevron_size - m.action_target) / 2.0,
        row.origin.y + (row.size.y - m.action_target) / 2.0,
        m.action_target,
        m.action_target,
    )
}

pub(crate) fn layer_node_icon(row: Rect, indent: f32, m: LayerPanelMetrics) -> Point2D {
    Point2D::new(
        row.origin.x + indent + m.chevron_size + CHEVRON_ICON_GAP,
        row.origin.y + (row.size.y - m.icon_size) / 2.0,
    )
}

/// From a row's indent to its label: chevron column, node icon, gap.
pub(crate) fn layer_label_offset(m: LayerPanelMetrics) -> f32 {
    m.chevron_size + CHEVRON_ICON_GAP + m.icon_size + ICON_LABEL_GAP
}

/// Where a layer row's label starts.
pub(crate) fn layer_label_x(row: Rect, indent: f32, m: LayerPanelMetrics) -> f32 {
    row.origin.x + indent + layer_label_offset(m)
}

/// Levels that get the full `indent_step` before deeper ones compress.
pub(crate) const FULL_INDENT_LEVELS: usize = 3;
/// Indent step past [`FULL_INDENT_LEVELS`]. An imported web page nests 15+
/// `div`s; a full step per level would leave those rows no name (#306).
pub(crate) const DEEP_INDENT_STEP: f32 = 4.0;
/// Average characters of label budget a row keeps at rest at any depth, as
/// far as the row width allows: 12 of the name plus the ellipsis. Deeper
/// levels stop indenting once this budget is reached.
pub(crate) const MIN_LABEL_CHARS: f32 = 13.0;
/// Heuristic avg-char-width factor for the chrome face (Manrope) at the
/// row font — a touch wider than the old system face, so a page label
/// ellipsizes before it runs under the delete glyph.
pub(crate) const TEXT_WIDTH_FACTOR: f32 = 0.56;
/// Between the chevron and the node icon.
const CHEVRON_ICON_GAP: f32 = 6.0;
/// Gap between the node icon and the label.
const ICON_LABEL_GAP: f32 = 6.0;
/// Horizontal inset of a layer row inside the panel, either side.
pub(crate) const ROW_INSET_X: f32 = 6.0;
/// Gap between the last trailing square and the row's edge.
const TRAILING_SLOT_INSET: f32 = 4.0;
/// Gap between the label's budget and the row's trailing edge at rest.
pub(crate) const ROW_TRAILING_PAD: f32 = 8.0;

/// Leading indent of a layer row at `depth` inside a `row_w`-wide row:
/// the row padding plus a depth term that compresses past
/// [`FULL_INDENT_LEVELS`] and is capped so the label keeps
/// [`MIN_LABEL_CHARS`]. Paint, hit testing, the drag ghost and the
/// tooltip all read it, so they cannot drift apart; the horizontal
/// content width takes the uncapped indent (see `layer_item_content_w`).
pub(crate) fn layer_indent(depth: usize, row_w: f32, m: LayerPanelMetrics) -> f32 {
    let full = depth.min(FULL_INDENT_LEVELS) as f32 * m.indent_step;
    let deep = depth.saturating_sub(FULL_INDENT_LEVELS) as f32 * DEEP_INDENT_STEP;
    let min_label_w = MIN_LABEL_CHARS * m.row_font * TEXT_WIDTH_FACTOR;
    let cap = row_w - m.row_pad_x - layer_label_offset(m) - ROW_TRAILING_PAD - min_label_w;
    // However narrow the card, the first level still steps in.
    let cap = cap.max(m.indent_step);
    m.row_pad_x + (full + deep).min(cap)
}
