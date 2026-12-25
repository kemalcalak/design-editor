//! Shared layout language of the settings window (#402): section titles and
//! borderless rows.
//!
//! A page is a list of sections; a section is a title over full-width rows
//! separated by hairlines, label left and control right. A row carries one
//! line (its label) or two (a description or a status under it), and its box
//! height follows from that alone, so a provider row, an MCP switch and a
//! General preference are the same object on every page.
//!
//! Everything here measures through [`fit_text`] / [`measure_settings_text`],
//! the window-shaped names for [`crate::widgets::text_metrics`], never
//! `RenderBackend::measure_text`, which is family-blind.

use crate::theme::Theme;
use crate::widgets::agent_settings_metrics::{row_h_one_line, row_h_two_line, ROW_TEXT_GAP};
pub(super) use crate::widgets::agent_settings_metrics::{SECTION_GAP, SECTION_HEADER_H};
use crate::widgets::chrome_density::metrics;
use crate::widgets::PaintCx;
use crate::{Color, Point2D, Rect, TextLayout};

/// The family every string of the window is drawn (and measured) in.
pub(super) const SETTINGS_FONT_FAMILY: &str = crate::widgets::home_surface::SANS;

pub(super) const ROW_LABEL_WEIGHT: u16 = 600;
pub(super) const ROW_DESC_FONT: f32 = 12.0;
pub(super) const ROW_DESC_WEIGHT: u16 = 500;
pub(super) const GROUP_TITLE_FONT: f32 = 12.0;

/// Label size of a row.
pub(super) fn row_label_font() -> f32 {
    metrics().settings_row_label_size
}

/// Nominal vertical metrics as a fraction of the font size. Row geometry has
/// to be computable without a backend, so the box maths uses these instead of
/// querying the font.
pub(super) const ASCENT_RATIO: f32 = 0.78;
pub(super) const DESCENT_RATIO: f32 = 0.22;
/// Space between the label's descender and the second line's ascender.
const ROW_LINE_GAP: f32 = 4.0;

/// How many lines of text a row carries; its box height follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RowLines {
    /// Label only.
    One,
    /// Label plus a description or status line.
    Two,
}

/// Baseline of the row's label from the row's top: its ink stack stands
/// centred in the box it gets.
pub(super) fn row_label_baseline(lines: RowLines) -> f32 {
    let label = row_label_font();
    let ink = match lines {
        RowLines::One => label,
        RowLines::Two => label + ROW_LINE_GAP + ROW_DESC_FONT,
    };
    (row_height(lines) - ink) / 2.0 + label * ASCENT_RATIO
}

/// Baseline of a two-line row's second line.
pub(super) fn row_second_line_baseline() -> f32 {
    row_label_baseline(RowLines::Two)
        + row_label_font() * DESCENT_RATIO
        + ROW_LINE_GAP
        + ROW_DESC_FONT * ASCENT_RATIO
}

/// Box height for a row carrying `lines` lines.
pub(super) fn row_height(lines: RowLines) -> f32 {
    match lines {
        RowLines::One => row_h_one_line(),
        RowLines::Two => row_h_two_line(),
    }
}

/// Diameter of the leading dot on a status.
pub(super) const STATUS_DOT: f32 = 7.0;
pub(super) const STATUS_DOT_GAP: f32 = 6.0;

/// Ellipsize `text` to `max_w`, measured in the family it is painted with.
pub(super) fn fit_text(cx: &mut PaintCx<'_>, text: &str, max_w: f32, font_size: f32) -> String {
    crate::widgets::text_metrics::fit_chrome(cx.backend, text, max_w, font_size)
}

/// [`fit_text`] at `weight`.
pub(super) fn fit_text_weighted(
    cx: &mut PaintCx<'_>,
    text: &str,
    max_w: f32,
    font_size: f32,
    weight: u16,
) -> String {
    crate::widgets::text_metrics::fit_chrome_weighted(cx.backend, text, max_w, font_size, weight)
}

/// Width of `text` in the family the window paints with.
pub(super) fn measure_settings_text(
    cx: &mut PaintCx<'_>,
    text: &str,
    font_size: f32,
    weight: u16,
) -> f32 {
    crate::widgets::text_metrics::measure_chrome_weighted(cx.backend, text, font_size, weight)
}

/// One run of settings text at a baseline.
pub(super) fn paint_run(
    cx: &mut PaintCx<'_>,
    text: &str,
    size: f32,
    weight: u16,
    color: Color,
    origin: Point2D,
) {
    if text.is_empty() {
        return;
    }
    let layout = TextLayout::single_run(
        text,
        SETTINGS_FONT_FAMILY,
        size,
        color.to_jian(),
        Point2D::ZERO,
    )
    .with_font_weight(weight);
    cx.backend.draw_text(&layout, origin);
}

/// The band of a section title whose section starts at `y`: the gap above
/// it, then the title.
pub(super) fn group_title_rect(content: Rect, y: f32) -> Rect {
    Rect::xywh(
        content.origin.x,
        y + SECTION_GAP,
        content.size.x,
        SECTION_HEADER_H,
    )
}

/// Height of a section title with the gap above it.
pub(super) const GROUP_TITLE_BLOCK_H: f32 = SECTION_GAP + SECTION_HEADER_H;

/// Paint a section title; `reserved` is the width its actions take on the
/// right.
pub(super) fn paint_group_title(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    title: &str,
    reserved: f32,
) {
    let budget = (rect.size.x - reserved).max(0.0);
    let title = fit_text_weighted(cx, title, budget, GROUP_TITLE_FONT, 600);
    paint_run(
        cx,
        &title,
        GROUP_TITLE_FONT,
        600,
        theme.muted_foreground,
        Point2D::new(
            rect.origin.x,
            jian_widgets::centered_text_baseline_y(rect, GROUP_TITLE_FONT),
        ),
    );
}

/// How much horizontal room a row's text column has: from `text_x` to the
/// left edge of whatever the row reserves on the right.
pub(super) fn row_text_budget(row: Rect, text_x: f32, reserved: f32) -> f32 {
    (row.origin.x + row.size.x - reserved - ROW_TEXT_GAP - text_x).max(0.0)
}

/// Right-aligned, vertically centred control slot inside `row`.
pub(super) fn row_control_rect(row: Rect, w: f32, h: f32) -> Rect {
    Rect::xywh(
        row.origin.x + row.size.x - w,
        row.origin.y + (row.size.y - h) / 2.0,
        w,
        h,
    )
}

/// Hairline along a row's bottom edge. Callers skip it on the last row of a
/// section.
pub(super) fn paint_row_hairline(cx: &mut PaintCx<'_>, theme: &Theme, row: Rect) {
    cx.backend.fill_rect(
        Rect::xywh(
            row.origin.x,
            row.origin.y + row.size.y - 1.0,
            row.size.x,
            1.0,
        ),
        theme.border,
    );
}

/// Row label, optionally with a muted description under it. `reserved` is
/// the width the row's control takes on the right.
pub(super) fn paint_row_label(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    row: Rect,
    label: &str,
    desc: Option<&str>,
    reserved: f32,
) {
    paint_row_label_at(cx, theme, row, row.origin.x, label, desc, reserved);
}

/// [`paint_row_label`] with the text column pushed in to `text_x`.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_row_label_at(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    row: Rect,
    text_x: f32,
    label: &str,
    desc: Option<&str>,
    reserved: f32,
) {
    let lines = if desc.is_some() {
        RowLines::Two
    } else {
        RowLines::One
    };
    paint_label_line(cx, theme, row, text_x, label, lines, reserved);
    if let Some(desc) = desc {
        let budget = row_text_budget(row, text_x, reserved);
        let desc = fit_text_weighted(cx, desc, budget, ROW_DESC_FONT, ROW_DESC_WEIGHT);
        paint_run(
            cx,
            &desc,
            ROW_DESC_FONT,
            ROW_DESC_WEIGHT,
            theme.muted_foreground,
            Point2D::new(text_x, row.origin.y + row_second_line_baseline()),
        );
    }
}

fn paint_label_line(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    row: Rect,
    text_x: f32,
    label: &str,
    lines: RowLines,
    reserved: f32,
) {
    let font = row_label_font();
    let budget = row_text_budget(row, text_x, reserved);
    let label = fit_text_weighted(cx, label, budget, font, ROW_LABEL_WEIGHT);
    paint_run(
        cx,
        &label,
        font,
        ROW_LABEL_WEIGHT,
        theme.foreground,
        Point2D::new(text_x, row.origin.y + row_label_baseline(lines)),
    );
}

/// Label for a row whose second line is a status: a coloured dot and one
/// line of text.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_row_status(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    row: Rect,
    text_x: f32,
    label: &str,
    status: &str,
    color: Color,
    reserved: f32,
) {
    paint_label_line(cx, theme, row, text_x, label, RowLines::Two, reserved);
    let baseline = row.origin.y + row_second_line_baseline();
    cx.backend.fill_oval(
        Rect::xywh(text_x, baseline - STATUS_DOT - 0.5, STATUS_DOT, STATUS_DOT),
        color,
    );
    let x = text_x + STATUS_DOT + STATUS_DOT_GAP;
    let budget = row_text_budget(row, x, reserved);
    let status = fit_text_weighted(cx, status, budget, ROW_DESC_FONT, ROW_DESC_WEIGHT);
    paint_run(
        cx,
        &status,
        ROW_DESC_FONT,
        ROW_DESC_WEIGHT,
        theme.muted_foreground,
        Point2D::new(x, baseline),
    );
}

#[cfg(test)]
#[path = "agent_settings_rows_tests.rs"]
mod tests;
