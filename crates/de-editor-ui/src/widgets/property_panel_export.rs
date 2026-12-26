//! Export-section paint code split out of
//! `property_panel_sections.rs` to honour the 800-line ceiling
//! (mirrors the `property_panel_fill.rs` split). Contains the
//! Export section itself (scale + format dropdowns, the scale one
//! only for raster formats, then the Export action button) plus the
//! inline scale / format select popups.

use crate::theme::Theme;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel::{EffectSummary, PropertyPanelAction};
use crate::widgets::property_panel_inputs::{
    column_gap, input_height, pad_x, paint_dropdown, paint_section_disclosure, paint_section_end,
    row_full, section_height, stacked_rows, ROW_GAP,
};
use crate::widgets::property_panel_interactions::InteractionSummary;
use crate::widgets::property_panel_layout::{
    action_button_rects_with_fill_picker, VisibleSections,
};
use crate::widgets::property_panel_sections::PropertyLabels;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout};

/// "1x" / "2x" / "3x" label for a raster export scale.
pub fn export_scale_label(scale: f32) -> &'static str {
    match crate::widgets::export_dialog::scale_index(scale) {
        1 => "1x",
        3 => "3x",
        _ => "2x",
    }
}

/// The Export dropdown row's rects at row origin `(x, y)` in a section
/// `width` wide: the scale dropdown (left half, `None` when the format
/// takes no scale, #224) and the format dropdown (right half, or the
/// whole row). Paint and the action walker both read this.
pub(crate) fn export_row_rects(
    x: f32,
    y: f32,
    width: f32,
    show_scale: bool,
) -> (Option<Rect>, Rect) {
    let usable_w = width - pad_x() * 2.0;
    if !show_scale {
        return (None, Rect::xywh(x + pad_x(), y, usable_w, input_height()));
    }
    let half_w = (usable_w - column_gap()) / 2.0;
    (
        Some(Rect::xywh(x + pad_x(), y, half_w, input_height())),
        Rect::xywh(
            x + pad_x() + half_w + column_gap(),
            y,
            half_w,
            input_height(),
        ),
    )
}

/// The Export button's rect, under the dropdown row whose top is `y`.
pub(crate) fn export_button_rect(x: f32, y: f32, width: f32) -> Rect {
    row_full(x, y + input_height() + ROW_GAP, width)
}

/// The whole Export section: its title, plus the dropdown row and the
/// Export button when open.
pub fn export_section_height(open: bool) -> f32 {
    section_height(stacked_rows(if open { 2 } else { 0 }))
}

/// Paint the Export section: a title that opens it, then — when `open` —
/// the dropdown row (scale + format, or format alone when `show_scale` is
/// false) and a full-width Export action button.
// Paint-context + geometry args threaded through; a struct adds no gain.
#[allow(clippy::too_many_arguments)]
pub fn paint_export_section(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    labels: &PropertyLabels,
    format: de_editor_core::ExportFormat,
    scale: f32,
    show_scale: bool,
    open: bool,
    x: f32,
    y: f32,
    width: f32,
) -> f32 {
    let height = export_section_height(open);
    let row_y = paint_section_disclosure(cx, theme, labels.export, open, x, y, width);
    if !open {
        return paint_section_end(cx, theme, x, y, width, height);
    }
    let (scale_rect, format_rect) = export_row_rects(x, row_y, width, show_scale);
    // Left dropdown: scale (raster formats only). Right dropdown (or
    // the whole row): format. Clicking either opens its inline select
    // popup (`paint_export_picker`); the full Export modal is reached
    // only via File ▸ Export Image.
    if let Some(scale_rect) = scale_rect {
        paint_dropdown(cx, theme, scale_rect, export_scale_label(scale));
    }
    paint_dropdown(cx, theme, format_rect, format.label());
    // Export action button — full-width primary button. Triggers a
    // direct export with the chosen scale + format (the host queues
    // `FileAction::ExportImageConfirm`, which pops the Save dialog).
    let btn = export_button_rect(x, row_y, width);
    jian_widgets::components::button::Button {
        label: labels.export,
        icon_paths: None,
        variant: jian_widgets::components::button::ButtonVariant::Primary,
        enabled: true,
        hovered: false,
        pressed: false,
        font_size: 12.0,
    }
    .paint(
        cx.backend,
        btn,
        &crate::widgets::button::tokens_from_theme(theme),
    );
    paint_section_end(cx, theme, x, y, width, height)
}

/// Paint the Export section's inline scale / format select popups.
/// Called by `PropertyPanel::paint` AFTER every section so the
/// popup overlays them. Row geometry comes straight from
/// `action_button_rects_with_fill_picker` — the same walker
/// `hit_test_action` uses — so the painted rows and the clickable
/// hit-rects can never drift apart. `hover` is the row index the
/// cursor is over (within the open picker), or `None`.
#[allow(clippy::too_many_arguments)]
pub fn paint_export_picker(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    panel_rect: Rect,
    visible: VisibleSections,
    effects: &[EffectSummary],
    fills: &[crate::widgets::property_panel::FillSummary],
    interactions: &InteractionSummary,
    scale_open: bool,
    format_open: bool,
    current_scale: f32,
    current_format: de_editor_core::ExportFormat,
    hover: Option<usize>,
) {
    use PropertyPanelAction as A;
    let rects = action_button_rects_with_fill_picker(
        panel_rect,
        visible,
        effects,
        fills,
        interactions,
        false,
        0,
        false,
        false,
        scale_open,
        format_open,
        false,
    );
    if scale_open {
        let rows: Vec<(&str, bool, Rect)> = rects
            .iter()
            .filter_map(|(a, r)| match a {
                A::SetExportScale(s) => Some((
                    export_scale_label(*s),
                    (*s - current_scale).abs() < 0.01,
                    *r,
                )),
                _ => None,
            })
            .collect();
        paint_select_popup(cx, theme, &rows, hover);
    }
    if format_open {
        let rows: Vec<(&str, bool, Rect)> = rects
            .iter()
            .filter_map(|(a, r)| match a {
                A::SetExportFormat(f) => Some((f.label(), *f == current_format, *r)),
                _ => None,
            })
            .collect();
        paint_select_popup(cx, theme, &rows, hover);
    }
}

/// Paint a select-popup background enclosing `rows` plus one label
/// per row. The active row is tinted + check-marked; the `hover`
/// row gets a lighter wash.
fn paint_select_popup(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rows: &[(&str, bool, Rect)],
    hover: Option<usize>,
) {
    let Some(bg) = export_picker_popup_rect(rows.iter().map(|(_, _, rect)| *rect)) else {
        return;
    };
    cx.backend.fill_round_rect(bg, 8.0, theme.popover);
    cx.backend.stroke_round_rect(bg, 8.0, theme.border, 1.0);
    for (i, (label, active, row)) in rows.iter().enumerate() {
        // Active selection wins over hover (stronger tint); a plain
        // hovered row gets the lighter `accent` wash.
        let wash = if *active {
            Some(theme.row_selected_primary)
        } else if hover == Some(i) {
            Some(theme.accent)
        } else {
            None
        };
        if let Some(color) = wash {
            let sel = Rect {
                origin: Point2D::new(row.origin.x + 2.0, row.origin.y + 2.0),
                size: Point2D::new(row.size.x - 4.0, row.size.y - 4.0),
            };
            cx.backend.fill_round_rect(sel, 6.0, color);
        }
        let text_color = if *active {
            theme.primary
        } else {
            theme.foreground
        };
        let lbl = TextLayout::single_run(
            label,
            crate::widgets::text_metrics::CHROME_FONT_FAMILY,
            12.0,
            (text_color).to_jian(),
            Point2D::new(0.0, 0.0),
        );
        cx.backend
            .draw_text(&lbl, Point2D::new(row.origin.x + 12.0, row.origin.y + 20.0));
        if *active {
            draw_icon(
                cx.backend,
                Icon::Check,
                Point2D::new(row.origin.x + row.size.x - 22.0, row.origin.y + 7.0),
                14.0,
                theme.primary,
                1.6,
            );
        }
    }
}

/// Popup chrome enclosing an Export picker's option rows. Paint and
/// host-facing containment both use this helper so the 4px horizontal
/// and 6px vertical chrome padding cannot drift away from the row walk.
pub(crate) fn export_picker_popup_rect(mut rows: impl Iterator<Item = Rect>) -> Option<Rect> {
    let first = rows.next()?;
    let last = rows.last().unwrap_or(first);
    Some(Rect {
        origin: Point2D::new(first.origin.x - 4.0, first.origin.y - 6.0),
        size: Point2D::new(
            first.size.x + 8.0,
            (last.origin.y + last.size.y) - (first.origin.y - 6.0) + 6.0,
        ),
    })
}
