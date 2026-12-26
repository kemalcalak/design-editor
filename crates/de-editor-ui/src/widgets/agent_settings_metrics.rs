//! The settings window's spacing: one set of numbers every
//! `agent_settings_*` surface measures against, so a row on the MCP page and
//! a row on the General page are the same row. The sizes that follow the
//! chrome density come from [`ChromeMetrics`](de_editor_core::chrome_metrics)
//! through the scope the panel enters; a literal in a sibling module is a bug
//! unless it is the size of one specific control.

use crate::widgets::chrome_density::metrics;

/// Clear space a row keeps between its text and the control on its right, so
/// a long label ellipsizes instead of colliding.
pub(super) const ROW_TEXT_GAP: f32 = 16.0;

/// Box height of a row that carries a label only.
pub(super) fn row_h_one_line() -> f32 {
    metrics().settings_row_height
}

/// Box height of a row with a description or a status line under its label.
pub(super) fn row_h_two_line() -> f32 {
    metrics().settings_row_tall_height
}

/// Space above a section title; the page's first section has it too.
pub(super) const SECTION_GAP: f32 = 14.0;
/// The band a section title and its actions stand in, above the first row.
pub(super) const SECTION_HEADER_H: f32 = 24.0;
/// Clear space every page keeps under its last row at full scroll.
pub(super) const CONTENT_TAIL_PAD: f32 = 24.0;

/// Horizontal inset from the window's edge to the content column.
pub(super) const CONTENT_PAD_X: f32 = 28.0;
/// Clear space between the content column's bottom and the window's edge.
pub(super) const CONTENT_PAD_BOTTOM: f32 = 12.0;
