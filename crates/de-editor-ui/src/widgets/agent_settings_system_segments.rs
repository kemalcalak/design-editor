//! The System tab's text-only segmented controls: Pencil smoothing (#88)
//! and Density (#402). One right-aligned track per row, equal segments,
//! the active one filled like the Appearance control's.

use crate::theme::Theme;
use crate::widgets::agent_settings_i18n::t as t_settings;
use crate::widgets::agent_settings_rows::{
    fit_text, measure_settings_text, paint_row_label, row_control_rect, SETTINGS_FONT_FAMILY,
};
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::editor_ui_state::EditorUiState;

pub(super) const SEGMENT_H: f32 = 30.0;
pub(super) const SEGMENT_PAD_X: f32 = 6.0;
/// Wide enough for the longest translation of "Comfortable".
pub(crate) const DENSITY_SEGMENT_W: f32 = 132.0;

/// Segment `index` of `count`, each `width` wide, on `row`.
pub(super) fn text_segment_rect(row: Rect, width: f32, count: usize, index: usize) -> Rect {
    let group = row_control_rect(row, width * count as f32, SEGMENT_H);
    Rect::xywh(
        group.origin.x + index as f32 * width,
        group.origin.y,
        width,
        SEGMENT_H,
    )
}

/// Paint one segment per label; `active` is the filled one.
pub(super) fn paint_text_segments(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    row: Rect,
    width: f32,
    labels: &[&str],
    active: Option<usize>,
) {
    let group = row_control_rect(row, width * labels.len() as f32, SEGMENT_H);
    cx.backend.stroke_round_rect(group, 8.0, theme.border, 1.0);
    for (i, label) in labels.iter().enumerate() {
        let seg = text_segment_rect(row, width, labels.len(), i);
        let color = if active == Some(i) {
            cx.backend.fill_round_rect(seg, 7.0, theme.muted);
            theme.foreground
        } else {
            theme.muted_foreground
        };
        let label = fit_text(cx, label, width - SEGMENT_PAD_X * 2.0, 12.0);
        let label_w = measure_settings_text(cx, &label, 12.0);
        let layout = TextLayout::single_run(
            &label,
            SETTINGS_FONT_FAMILY,
            12.0,
            color.to_jian(),
            Point2D::new(0.0, 0.0),
        );
        cx.backend.draw_text(
            &layout,
            Point2D::new(
                seg.origin.x + (width - label_w) / 2.0,
                seg.origin.y + SEGMENT_H / 2.0 + 4.0,
            ),
        );
    }
}

pub(super) fn density_segment_rect(row: Rect, index: usize) -> Rect {
    text_segment_rect(row, DENSITY_SEGMENT_W, ChromeDensity::ALL.len(), index)
}

pub(super) fn paint_density_row(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    ui: &EditorUiState,
    row: Rect,
) {
    let labels = ChromeDensity::ALL.map(|density| {
        let key = match density {
            ChromeDensity::Compact => "settings.system.densityCompact",
            ChromeDensity::Comfortable => "settings.system.densityComfortable",
        };
        t_settings(ui, key)
    });
    paint_row_label(
        cx,
        theme,
        row,
        t_settings(ui, "settings.system.density"),
        Some(t_settings(ui, "settings.system.densityDesc")),
        DENSITY_SEGMENT_W * labels.len() as f32 + 16.0,
    );
    let active = ChromeDensity::ALL
        .iter()
        .position(|density| *density == ui.chrome_density);
    paint_text_segments(cx, theme, row, DENSITY_SEGMENT_W, &labels, active);
}
