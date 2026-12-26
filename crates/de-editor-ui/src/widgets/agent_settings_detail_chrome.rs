//! Shared chrome for the Agents tab's detail pane (#26): the title block
//! with its switch, labelled inputs, segmented controls, the model
//! checklist and the footer buttons. The API, CLI and ACP panes compose
//! these so the three read as one form.

use crate::theme::Theme;
use crate::widgets::agent_settings_rows::{fit_text, SETTINGS_FONT_FAMILY};
use crate::widgets::agent_settings_switch::{SETTINGS_SWITCH_H, SETTINGS_SWITCH_W};
use crate::widgets::button::tokens_from_theme;
use crate::widgets::home_surface::MONO;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::text_input_backend::BaselineAdjustingBackend;
use crate::widgets::text_metrics::{fit_in_family, measure_in_family_weighted};
use crate::widgets::PaintCx;
use crate::{Color, Point2D, Rect, TextLayout};

pub(crate) const TITLE_FONT: f32 = 14.0;
pub(crate) const SUBTITLE_FONT: f32 = 12.0;
pub(crate) const LABEL_FONT: f32 = 12.0;
pub(crate) const VALUE_FONT: f32 = 12.0;
/// Title block: title over one muted line.
pub(crate) const HEADER_H: f32 = 48.0;
/// Baselines of the title and its muted line, from the block's top.
const TITLE_BASELINE: f32 = 16.0;
const SUBTITLE_BASELINE: f32 = 35.0;
/// A field label's band above its input.
pub(crate) const LABEL_H: f32 = 24.0;
pub(crate) const INPUT_H: f32 = 30.0;
pub(crate) const INPUT_PAD_X: f32 = 10.0;
/// Vertical space between two fields.
pub(crate) const FIELD_GAP: f32 = 12.0;
pub(crate) const BUTTON_H: f32 = 28.0;
pub(crate) const CHECK_ROW_H: f32 = 28.0;
pub(crate) const CHECK_BOX_PAD: f32 = 4.0;
/// Rows a checklist shows before it scrolls.
pub(crate) const CHECK_MAX_ROWS: usize = 8;
const CHECK_SIZE: f32 = 16.0;
/// Segmented control: label size, room around each label, track inset.
const SEGMENT_FONT: f32 = 12.0;
const SEGMENT_PAD_X: f32 = 18.0;
/// The least room a cut label keeps on each side.
const SEGMENT_MIN_PAD_X: f32 = 4.0;
const SEGMENT_TRACK_PAD: f32 = 4.0;
/// Footer button: padding the width estimate adds per side, the smaller
/// padding the painted label is fitted within, and an icon's slot.
const BUTTON_PAD_X: f32 = 14.0;
const BUTTON_FIT_PAD_X: f32 = 10.0;
const ICON_SLOT: f32 = 20.0;
/// Gap between the title block and the first field, and between the last
/// field and the footer row.
pub(crate) const BODY_TOP_GAP: f32 = 8.0;
pub(crate) const FOOTER_GAP: f32 = 20.0;
const RADIUS: f32 = 7.0;

/// One run of text at a baseline.
#[allow(clippy::too_many_arguments)]
pub(crate) fn text(
    cx: &mut PaintCx<'_>,
    value: &str,
    size: f32,
    color: Color,
    weight: u16,
    family: &str,
    x: f32,
    baseline: f32,
) {
    let layout =
        TextLayout::single_run(value, family, size, color.to_jian(), Point2D::new(0.0, 0.0))
            .with_font_weight(weight);
    cx.backend.draw_text(&layout, Point2D::new(x, baseline));
}

/// Baseline that centres one line of `size` text in `rect`.
pub(crate) fn centred_baseline(rect: Rect, size: f32) -> f32 {
    jian_widgets::centered_text_baseline_y(rect, size)
}

/// The next labelled field down a pane: its label band, then a `w`×`h`
/// input at `x`; `y` advances past it and the gap to the next field.
pub(crate) fn next_field(x: f32, y: &mut f32, w: f32, h: f32) -> Rect {
    *y += LABEL_H;
    let rect = Rect::xywh(x, *y, w, h);
    *y += h + FIELD_GAP;
    rect
}

/// The enable switch at the right of the title block.
pub(crate) fn header_switch_rect(detail: Rect) -> Rect {
    Rect::xywh(
        detail.origin.x + detail.size.x - SETTINGS_SWITCH_W,
        detail.origin.y + 6.0,
        SETTINGS_SWITCH_W,
        SETTINGS_SWITCH_H,
    )
}

/// Title and subtitle; `switch` paints the enable switch at the right.
pub(crate) fn paint_header(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    detail: Rect,
    title: &str,
    subtitle: &str,
    switch: Option<bool>,
) {
    let reserved = if switch.is_some() {
        SETTINGS_SWITCH_W + 16.0
    } else {
        0.0
    };
    let budget = (detail.size.x - reserved).max(0.0);
    let title = fit_text(cx, title, budget, TITLE_FONT);
    text(
        cx,
        &title,
        TITLE_FONT,
        theme.foreground,
        600,
        SETTINGS_FONT_FAMILY,
        detail.origin.x,
        detail.origin.y + TITLE_BASELINE,
    );
    let subtitle = fit_text(cx, subtitle, budget, SUBTITLE_FONT);
    text(
        cx,
        &subtitle,
        SUBTITLE_FONT,
        theme.muted_foreground,
        400,
        SETTINGS_FONT_FAMILY,
        detail.origin.x,
        detail.origin.y + SUBTITLE_BASELINE,
    );
    if let Some(on) = switch {
        crate::widgets::agent_settings_switch::paint_settings_switch(
            cx,
            theme,
            header_switch_rect(detail),
            on,
        );
    }
}

/// A field's label, painted in the band above `input`.
pub(crate) fn paint_label(cx: &mut PaintCx<'_>, theme: &Theme, label: &str, input: Rect) {
    text(
        cx,
        label,
        LABEL_FONT,
        theme.muted_foreground,
        500,
        SETTINGS_FONT_FAMILY,
        input.origin.x,
        input.origin.y - 8.0,
    );
}

/// An input box; focused boxes take the primary ring.
pub(crate) fn paint_input_box(cx: &mut PaintCx<'_>, theme: &Theme, input: Rect, focused: bool) {
    crate::widgets::agent_settings_controls::paint_field(cx, theme, input, focused);
}

/// The static value of an unfocused input, ellipsized to the box.
/// `trailing` reserves room for an icon at the right edge.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_input_value(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    input: Rect,
    value: &str,
    placeholder: &str,
    mono: bool,
    trailing: f32,
) {
    let (shown, color) = if value.is_empty() {
        (placeholder, theme.muted_subtle)
    } else {
        (value, theme.foreground)
    };
    let budget = (input.size.x - INPUT_PAD_X * 2.0 - trailing).max(0.0);
    let family = if mono { MONO } else { SETTINGS_FONT_FAMILY };
    let fitted = fit_in_family(cx.backend, shown, budget, VALUE_FONT, family);
    text(
        cx,
        &fitted,
        VALUE_FONT,
        color,
        400,
        family,
        input.origin.x + INPUT_PAD_X,
        centred_baseline(input, VALUE_FONT),
    );
}

/// Segmented control over `labels`, `active` highlighted.
pub(crate) fn paint_segmented(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    labels: &[&str],
    active: Option<usize>,
) {
    // A narrow pane gives a cell less than its label wants: cut the label
    // there, or it paints over its neighbour.
    let cell = (rect.size.x - SEGMENT_TRACK_PAD * 2.0) / labels.len().max(1) as f32;
    let fitted: Vec<String> = labels
        .iter()
        .map(|label| {
            let room = (cell - SEGMENT_MIN_PAD_X * 2.0).max(0.0);
            fit_in_family(cx.backend, label, room, SEGMENT_FONT, SEGMENT_FAMILY)
        })
        .collect();
    let labels: Vec<&str> = fitted.iter().map(String::as_str).collect();
    // The track under the cells: in Light the chosen white one needs it.
    cx.backend.fill_round_rect(rect, RADIUS, theme.muted);
    jian_widgets::components::toggle_group::ToggleGroup {
        options: &labels,
        icons: None,
        active: active.unwrap_or(usize::MAX),
        hover: None,
        font_size: SEGMENT_FONT,
    }
    // `ToggleGroup` draws its labels in `SEGMENT_FAMILY` but centres them
    // on the family-blind `measure_text`; measuring through the override
    // face keeps each label centred in the cell `segmented_width` sized
    // from that face (#440).
    .paint(
        &mut BaselineAdjustingBackend {
            inner: &mut *cx.backend,
            baseline_delta_y: 0.0,
            font_family: Some(SEGMENT_FAMILY),
            font_weight: None,
        },
        rect,
        &segment_tokens(theme),
    );
}

/// The active segment reads as a raised chip on the track, not as a
/// primary-filled button: a choice between formats, not an action.
fn segment_tokens(theme: &Theme) -> jian_widgets::Tokens {
    let mut tokens = tokens_from_theme(theme);
    tokens.primary = crate::widgets::agent_settings_controls::segment_fill(theme);
    tokens.primary_foreground = theme.foreground;
    tokens
}

/// The segment of a `count`-segment control under `point`.
pub(crate) fn segment_at(rect: Rect, count: usize, point: Point2D) -> Option<usize> {
    jian_widgets::components::toggle_group::ToggleGroup::segment_at(rect, count, point)
}

/// The face jian's `ToggleGroup` paints segment labels in
/// (`jian_widgets::components::toggle_group`).
const SEGMENT_FAMILY: &str = "Inter";

/// Width a segmented control needs for `labels`, measured in the face the
/// segments are painted in (#440). `ToggleGroup` splits the control into
/// equal cells, so every cell is as wide as the widest label needs.
pub(crate) fn segmented_width(widths: &mut LabelWidths<'_>, labels: &[&str]) -> f32 {
    let cell = labels
        .iter()
        .map(|label| widths.styled(label, SEGMENT_FONT, SEGMENT_FAMILY, 400))
        .fold(0.0, f32::max)
        + SEGMENT_PAD_X * 2.0;
    cell * labels.len() as f32 + SEGMENT_TRACK_PAD * 2.0
}

/// Height of a checklist box with `rows` rows (capped, then it scrolls).
pub(crate) fn checklist_height(rows: usize) -> f32 {
    rows.clamp(1, CHECK_MAX_ROWS) as f32 * CHECK_ROW_H + CHECK_BOX_PAD * 2.0
}

/// How far a checklist with `rows` rows can scroll.
pub(crate) fn checklist_scroll_max(rows: usize) -> f32 {
    rows.saturating_sub(CHECK_MAX_ROWS) as f32 * CHECK_ROW_H
}

/// The stored checklist scroll, clamped to `rows` — the list can shrink
/// under a stale offset when the selection or the catalog changes.
pub(crate) fn checklist_scroll(offset: f32, rows: usize) -> f32 {
    offset.clamp(0.0, checklist_scroll_max(rows))
}

/// Row `index` of a checklist, before clipping to the box.
pub(crate) fn checklist_row_rect(boxed: Rect, index: usize, scroll: f32) -> Rect {
    Rect::xywh(
        boxed.origin.x + CHECK_BOX_PAD,
        boxed.origin.y + CHECK_BOX_PAD + index as f32 * CHECK_ROW_H - scroll,
        boxed.size.x - CHECK_BOX_PAD * 2.0,
        CHECK_ROW_H,
    )
}

/// The checklist row under `point`, scroll included.
pub(crate) fn checklist_row_at(
    boxed: Rect,
    rows: usize,
    scroll: f32,
    point: Point2D,
) -> Option<usize> {
    let inner = Rect::xywh(
        boxed.origin.x,
        boxed.origin.y + CHECK_BOX_PAD,
        boxed.size.x,
        boxed.size.y - CHECK_BOX_PAD * 2.0,
    );
    if !inner.contains(point) {
        return None;
    }
    (0..rows).find(|row| checklist_row_rect(boxed, *row, scroll).contains(point))
}

/// One checklist row's state.
pub(crate) struct CheckRow<'a> {
    pub(crate) label: &'a str,
    pub(crate) checked: bool,
}

/// An outlined list of mono model ids with checkboxes.
pub(crate) fn paint_checklist(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    boxed: Rect,
    rows: &[CheckRow<'_>],
    scroll: f32,
    hover: Option<usize>,
) {
    cx.backend
        .stroke_round_rect(boxed, RADIUS, theme.border, 1.0);
    cx.backend.save();
    cx.backend.clip_rect(Rect::xywh(
        boxed.origin.x,
        boxed.origin.y + CHECK_BOX_PAD,
        boxed.size.x,
        boxed.size.y - CHECK_BOX_PAD * 2.0,
    ));
    for (index, row) in rows.iter().enumerate() {
        let rect = checklist_row_rect(boxed, index, scroll);
        if rect.origin.y + rect.size.y < boxed.origin.y
            || rect.origin.y > boxed.origin.y + boxed.size.y
        {
            continue;
        }
        if hover == Some(index) {
            cx.backend.fill_round_rect(rect, 6.0, theme.muted);
        }
        let check = Rect::xywh(
            rect.origin.x + 8.0,
            rect.origin.y + (rect.size.y - CHECK_SIZE) / 2.0,
            CHECK_SIZE,
            CHECK_SIZE,
        );
        if row.checked {
            cx.backend.fill_round_rect(check, 4.0, theme.primary);
            draw_icon(
                cx.backend,
                Icon::Check,
                Point2D::new(check.origin.x + 2.0, check.origin.y + 2.0),
                CHECK_SIZE - 4.0,
                theme.primary_foreground,
                2.2,
            );
        } else {
            cx.backend.stroke_round_rect(check, 4.0, theme.border, 1.2);
        }
        let x = check.origin.x + CHECK_SIZE + 12.0;
        let budget = (rect.origin.x + rect.size.x - 8.0 - x).max(0.0);
        let label = fit_text(cx, row.label, budget, VALUE_FONT);
        text(
            cx,
            &label,
            VALUE_FONT,
            if row.checked {
                theme.foreground
            } else {
                theme.muted_foreground
            },
            400,
            MONO,
            x,
            centred_baseline(rect, VALUE_FONT),
        );
    }
    cx.backend.restore();
}

/// How a footer button reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ButtonKind {
    Primary,
    Secondary,
}

/// Weight a footer button's label is painted (and measured) at.
const BUTTON_LABEL_WEIGHT: u16 = 600;

/// A footer button's width: its label as [`paint_button`] draws it, the
/// padding and the icon slot (#440).
pub(crate) fn button_width(widths: &mut LabelWidths<'_>, label: &str, icon: bool) -> f32 {
    widths.styled(label, VALUE_FONT, SETTINGS_FONT_FAMILY, BUTTON_LABEL_WEIGHT)
        + BUTTON_PAD_X * 2.0
        + if icon { ICON_SLOT } else { 0.0 }
}

/// A rounded footer button.
pub(crate) fn paint_button(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    label: &str,
    icon: Option<Icon>,
    kind: ButtonKind,
) {
    let ink = match kind {
        ButtonKind::Primary => {
            cx.backend.fill_round_rect(rect, RADIUS, theme.primary);
            theme.primary_foreground
        }
        ButtonKind::Secondary => {
            cx.backend.fill_round_rect(rect, RADIUS, theme.muted);
            theme.foreground
        }
    };
    let icon_w = if icon.is_some() { ICON_SLOT } else { 0.0 };
    // The label is fitted and centred at the face and weight it is drawn
    // in; a button narrower than its label (capped by its column) fits it
    // rather than letting it spill past the border.
    let mut measure = |s: &str| {
        measure_in_family_weighted(
            cx.backend,
            s,
            VALUE_FONT,
            SETTINGS_FONT_FAMILY,
            BUTTON_LABEL_WEIGHT,
        )
    };
    let budget = (rect.size.x - BUTTON_FIT_PAD_X * 2.0 - icon_w).max(0.0);
    let label = crate::util::ellipsize_to_width(label, budget, &mut measure);
    let label = label.as_str();
    let label_w = measure(label);
    let mut x = rect.origin.x + (rect.size.x - label_w - icon_w) / 2.0;
    if let Some(icon) = icon {
        draw_icon(
            cx.backend,
            icon,
            Point2D::new(x, rect.origin.y + (rect.size.y - 14.0) / 2.0),
            14.0,
            ink,
            1.7,
        );
        x += icon_w;
    }
    text(
        cx,
        label,
        VALUE_FONT,
        ink,
        BUTTON_LABEL_WEIGHT,
        SETTINGS_FONT_FAMILY,
        x,
        centred_baseline(rect, VALUE_FONT),
    );
}

/// A square icon-only button (remove).
pub(crate) fn paint_icon_button(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    icon: Icon,
    color: Color,
) {
    cx.backend.fill_round_rect(rect, RADIUS, theme.muted);
    draw_icon(
        cx.backend,
        icon,
        Point2D::new(
            rect.origin.x + (rect.size.x - 14.0) / 2.0,
            rect.origin.y + (rect.size.y - 14.0) / 2.0,
        ),
        14.0,
        color,
        1.7,
    );
}

/// A status line: a leading glyph and one fitted line of text.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_status(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    x: f32,
    row: Rect,
    icon: Icon,
    color: Color,
    label: &str,
    max_w: f32,
) {
    let glyph = 14.0;
    draw_icon(
        cx.backend,
        icon,
        Point2D::new(x, row.origin.y + (row.size.y - glyph) / 2.0),
        glyph,
        color,
        1.7,
    );
    let label = fit_text(cx, label, (max_w - glyph - 8.0).max(0.0), LABEL_FONT);
    text(
        cx,
        &label,
        LABEL_FONT,
        theme.muted_foreground,
        400,
        SETTINGS_FONT_FAMILY,
        x + glyph + 8.0,
        centred_baseline(row, LABEL_FONT),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checklist_caps_its_height_and_scrolls_the_rest() {
        assert_eq!(checklist_height(3), 3.0 * CHECK_ROW_H + CHECK_BOX_PAD * 2.0);
        assert_eq!(checklist_height(20), checklist_height(CHECK_MAX_ROWS));
        assert_eq!(checklist_scroll_max(3), 0.0);
        assert_eq!(checklist_scroll_max(10), 2.0 * CHECK_ROW_H);
    }

    #[test]
    fn checklist_rows_map_back_through_the_scroll() {
        let boxed = Rect::xywh(0.0, 0.0, 300.0, checklist_height(10));
        let row = checklist_row_rect(boxed, 0, 0.0);
        let mid = Point2D::new(40.0, row.origin.y + 10.0);
        assert_eq!(checklist_row_at(boxed, 10, 0.0, mid), Some(0));
        assert_eq!(checklist_row_at(boxed, 10, CHECK_ROW_H, mid), Some(1));
        assert_eq!(
            checklist_row_at(boxed, 10, 0.0, Point2D::new(40.0, -5.0)),
            None
        );
    }

    /// Two labels wider than their cells used to run over each other.
    #[test]
    fn a_segment_too_narrow_for_its_label_cuts_it() {
        let mut backend = crate::widgets::test_family_gap_backend::FamilyGapBackend::default();
        let mut cx = PaintCx {
            backend: &mut backend,
        };
        let rect = Rect::xywh(0.0, 0.0, 112.0, 30.0);
        let labels = ["OpenAI-compatible", "Anthropic"];
        paint_segmented(&mut cx, &Theme::light(), rect, &labels, Some(0));
        let first = &backend.runs[0].text;
        assert!(first.ends_with('…'), "{first}");
    }
}
