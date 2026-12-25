//! The settings window's controls (#402): segments, selects, number fields
//! and buttons, 28 px high on the window's one surface. Each control's rect
//! is a function of its labels through [`LabelWidths`], so the box that is
//! painted is the box that is pressed.

use crate::theme::Theme;
use crate::widgets::agent_settings_rows::{
    fit_text_weighted, measure_settings_text, paint_run, row_control_rect, SETTINGS_FONT_FAMILY,
};
use crate::widgets::agent_settings_switch::{SETTINGS_SWITCH_H, SETTINGS_SWITCH_W};
use crate::widgets::button::paint_button_feedback_wash;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::PaintCx;
use crate::{Color, Point2D, Rect};
use jian_widgets::centered_text_baseline_y;

pub(super) const CONTROL_H: f32 = 28.0;
pub(super) const CONTROL_R: f32 = 7.0;
pub(super) const CONTROL_FONT: f32 = 12.0;
pub(super) const CONTROL_WEIGHT: u16 = 600;

const SEGMENT_PAD_X: f32 = 11.0;
const SEGMENT_TRACK_PAD: f32 = 2.0;
/// A row's segments leave its label at least this much.
const SEGMENT_LABEL_ROOM: f32 = 96.0;
const SELECT_PAD_X: f32 = 10.0;
pub(super) const SELECT_CHEVRON: f32 = 12.0;
const BUTTON_PAD_X: f32 = 12.0;
const BUTTON_ICON: f32 = 13.0;
const BUTTON_ICON_GAP: f32 = 6.0;
pub(super) const NUMBER_W: f32 = 62.0;
pub(super) const NUMBER_PAD_X: f32 = 10.0;
const NUMBER_GAP: f32 = 6.0;

fn label_width(widths: &mut LabelWidths<'_>, label: &str) -> f32 {
    widths.styled(label, CONTROL_FONT, SETTINGS_FONT_FAMILY, CONTROL_WEIGHT)
}

/// One rect per label, right-aligned on `row`, each as wide as its label.
/// Labels too long for the row share what there is.
pub(super) fn segment_rects(widths: &mut LabelWidths<'_>, row: Rect, labels: &[&str]) -> Vec<Rect> {
    let mut cells: Vec<f32> = labels
        .iter()
        .map(|label| (label_width(widths, label) + 2.0 * SEGMENT_PAD_X).ceil())
        .collect();
    let total: f32 = cells.iter().sum();
    let room = (row.size.x - SEGMENT_LABEL_ROOM - 2.0 * SEGMENT_TRACK_PAD).max(60.0);
    if total > room {
        for cell in &mut cells {
            *cell *= room / total;
        }
    }
    let width = cells.iter().sum::<f32>() + 2.0 * SEGMENT_TRACK_PAD;
    let track = row_control_rect(row, width, CONTROL_H);
    let mut x = track.origin.x + SEGMENT_TRACK_PAD;
    cells
        .into_iter()
        .map(|w| {
            let cell = Rect::xywh(
                x,
                track.origin.y + SEGMENT_TRACK_PAD,
                w,
                CONTROL_H - 2.0 * SEGMENT_TRACK_PAD,
            );
            x += w;
            cell
        })
        .collect()
}

/// The segment under `point`; the track's edge belongs to the nearest one.
pub(super) fn segment_at(row: Rect, labels: &[&str], point: Point2D) -> Option<usize> {
    segment_rects(&mut LabelWidths::cached(), row, labels)
        .iter()
        .position(|cell| {
            Rect::xywh(
                cell.origin.x,
                cell.origin.y - SEGMENT_TRACK_PAD,
                cell.size.x,
                CONTROL_H,
            )
            .contains(point)
        })
}

/// Paint the segments; returns the width they take on the row.
pub(super) fn paint_segments(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    row: Rect,
    labels: &[&str],
    active: Option<usize>,
) -> f32 {
    let cells = segment_rects(&mut LabelWidths::measuring(&mut *cx.backend), row, labels);
    let Some(first) = cells.first() else {
        return 0.0;
    };
    let left = first.origin.x - SEGMENT_TRACK_PAD;
    let width = row.origin.x + row.size.x - left;
    let track = Rect::xywh(left, first.origin.y - SEGMENT_TRACK_PAD, width, CONTROL_H);
    cx.backend.fill_round_rect(track, CONTROL_R, theme.muted);
    for (i, (cell, label)) in cells.iter().zip(labels).enumerate() {
        let on = active == Some(i);
        if on {
            cx.backend
                .fill_round_rect(*cell, CONTROL_R - 2.0, segment_fill(theme));
        }
        let ink = if on {
            theme.foreground
        } else {
            theme.muted_foreground
        };
        paint_centred(cx, *cell, label, cell.size.x - 6.0, ink);
    }
    width
}

/// The segment on show in its track.
pub(super) fn segment_fill(theme: &Theme) -> Color {
    if theme.card.r > 0.5 {
        Color::WHITE
    } else {
        Color {
            r: 0x33 as f32 / 255.0,
            g: 0x35 as f32 / 255.0,
            b: 0x3E as f32 / 255.0,
            a: 1.0,
        }
    }
}

fn paint_centred(cx: &mut PaintCx<'_>, rect: Rect, label: &str, budget: f32, ink: Color) {
    let label = fit_text_weighted(cx, label, budget, CONTROL_FONT, CONTROL_WEIGHT);
    let w = measure_settings_text(cx, &label, CONTROL_FONT, CONTROL_WEIGHT);
    paint_run(
        cx,
        &label,
        CONTROL_FONT,
        CONTROL_WEIGHT,
        ink,
        Point2D::new(
            rect.origin.x + (rect.size.x - w) / 2.0,
            centered_text_baseline_y(rect, CONTROL_FONT),
        ),
    );
}

/// A select `width` wide at the right of `row`.
pub(super) fn select_rect(row: Rect, width: f32) -> Rect {
    row_control_rect(row, width, CONTROL_H)
}

pub(super) fn paint_select(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    value: &str,
    hovered: bool,
    pressed: bool,
) {
    cx.backend.fill_round_rect(rect, CONTROL_R, theme.muted);
    if hovered || pressed {
        paint_button_feedback_wash(cx.backend, theme, rect, CONTROL_R, hovered, pressed);
    }
    let budget = rect.size.x - 2.0 * SELECT_PAD_X - SELECT_CHEVRON - 4.0;
    let value = fit_text_weighted(cx, value, budget, CONTROL_FONT, CONTROL_WEIGHT);
    paint_run(
        cx,
        &value,
        CONTROL_FONT,
        CONTROL_WEIGHT,
        theme.foreground,
        Point2D::new(
            rect.origin.x + SELECT_PAD_X,
            centered_text_baseline_y(rect, CONTROL_FONT),
        ),
    );
    draw_icon(
        cx.backend,
        Icon::ChevronDown,
        Point2D::new(
            rect.origin.x + rect.size.x - SELECT_PAD_X - SELECT_CHEVRON,
            rect.origin.y + (rect.size.y - SELECT_CHEVRON) / 2.0,
        ),
        SELECT_CHEVRON,
        theme.muted_foreground,
        1.7,
    );
}

/// A button's look: filled with the accent, on the quiet ground, or bare.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsButton {
    Primary,
    Secondary,
    /// No ground until hovered: a section title's actions.
    Ghost,
}

/// Width of a button holding `label`, with room for an icon.
pub(super) fn button_width(widths: &mut LabelWidths<'_>, label: &str, icon: bool) -> f32 {
    let icon = if icon {
        BUTTON_ICON + BUTTON_ICON_GAP
    } else {
        0.0
    };
    (label_width(widths, label) + 2.0 * BUTTON_PAD_X + icon).ceil()
}

/// Paint a button with hover and press feedback.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_settings_button(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    label: &str,
    icon: Option<Icon>,
    kind: SettingsButton,
    hovered: bool,
    pressed: bool,
) {
    let ink = match kind {
        SettingsButton::Primary => {
            cx.backend.fill_round_rect(rect, CONTROL_R, theme.primary);
            theme.primary_foreground
        }
        SettingsButton::Secondary => {
            cx.backend.fill_round_rect(rect, CONTROL_R, theme.muted);
            theme.foreground
        }
        SettingsButton::Ghost => theme.muted_foreground,
    };
    if hovered || pressed {
        paint_button_feedback_wash(cx.backend, theme, rect, CONTROL_R, hovered, pressed);
    }
    let icon_w = if icon.is_some() {
        BUTTON_ICON + BUTTON_ICON_GAP
    } else {
        0.0
    };
    let budget = (rect.size.x - 12.0 - icon_w).max(0.0);
    let label = fit_text_weighted(cx, label, budget, CONTROL_FONT, CONTROL_WEIGHT);
    let w = measure_settings_text(cx, &label, CONTROL_FONT, CONTROL_WEIGHT);
    let mut x = rect.origin.x + (rect.size.x - w - icon_w) / 2.0;
    if let Some(icon) = icon {
        draw_icon(
            cx.backend,
            icon,
            Point2D::new(x, rect.origin.y + (rect.size.y - BUTTON_ICON) / 2.0),
            BUTTON_ICON,
            ink,
            1.7,
        );
        x += icon_w;
    }
    paint_run(
        cx,
        &label,
        CONTROL_FONT,
        CONTROL_WEIGHT,
        ink,
        Point2D::new(x, centered_text_baseline_y(rect, CONTROL_FONT)),
    );
}

/// A square icon-only button on the quiet ground or bare.
pub(super) fn paint_icon_button(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    icon: Icon,
    ink: Color,
    hovered: bool,
    pressed: bool,
) {
    if hovered || pressed {
        paint_button_feedback_wash(cx.backend, theme, rect, CONTROL_R, hovered, pressed);
    }
    let size = 14.0;
    draw_icon(
        cx.backend,
        icon,
        Point2D::new(
            rect.origin.x + (rect.size.x - size) / 2.0,
            rect.origin.y + (rect.size.y - size) / 2.0,
        ),
        size,
        ink,
        1.7,
    );
}

/// The switch at the right of `row`.
pub(super) fn switch_rect(row: Rect) -> Rect {
    row_control_rect(row, SETTINGS_SWITCH_W, SETTINGS_SWITCH_H)
}

/// Where a press counts as the switch: a little more than it shows.
pub(super) fn switch_target(switch: Rect) -> Rect {
    Rect::xywh(
        switch.origin.x - 6.0,
        switch.origin.y - 6.0,
        switch.size.x + 12.0,
        switch.size.y + 12.0,
    )
}

/// Number field `index` of `count` at the right of `row`.
pub(super) fn number_rect(row: Rect, index: usize, count: usize) -> Rect {
    let total = count as f32 * NUMBER_W + count.saturating_sub(1) as f32 * NUMBER_GAP;
    let group = row_control_rect(row, total, CONTROL_H);
    Rect::xywh(
        group.origin.x + index as f32 * (NUMBER_W + NUMBER_GAP),
        group.origin.y,
        NUMBER_W,
        CONTROL_H,
    )
}

/// The ground of an editable field, ringed while it has the caret.
pub(super) fn paint_field(cx: &mut PaintCx<'_>, theme: &Theme, rect: Rect, focused: bool) {
    cx.backend.fill_round_rect(rect, CONTROL_R, theme.muted);
    if focused {
        cx.backend
            .stroke_round_rect(rect, CONTROL_R, theme.primary, 1.5);
    }
}
