//! Paint helpers + small leaf utilities for `LayerPanel`,
//! extracted to keep `layer_panel.rs` under the 800-line cap.

use crate::theme::Theme;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel_text_input::paint_text_input_view_value;
use crate::widgets::text_metrics::{measure_chrome_weighted, CHROME_FONT_FAMILY};
use crate::widgets::PaintCx;
use crate::{Color, Point2D, Rect, RenderBackend, TextLayout};
use jian_core::text_input::TextInputState;

use super::layer_panel::LayerItem;
use super::layer_panel_metrics::{
    glyph_rect_in, header_button_target, layer_action_targets, layer_indent, layer_label_x,
    layer_node_icon, LayerPanelMetrics, HEADER_ICON, ROW_TRAILING_PAD, TEXT_WIDTH_FACTOR,
};

/// Weight of a page's or layer's name, and of the page or layer in use.
pub(super) const ROW_WEIGHT: u16 = 500;
pub(super) const ROW_WEIGHT_SELECTED: u16 = 600;
pub(super) const PAGE_WEIGHT_ACTIVE: u16 = 700;

/// Approx pixel width — heuristic only, no Skia measurement.
pub(super) fn approx_text_width(s: &str, font_size: f32) -> f32 {
    s.chars().count() as f32 * font_size * TEXT_WIDTH_FACTOR
}

/// `s` cut to `max_w` as painted at `weight`, with a `…` suffix.
///
/// Rows repaint every frame, and measuring a long name's binary search took
/// ~7% of an animated canvas frame (#208), so results are memoized while
/// the host reports a stable font generation (see
/// [`super::canvas_text_layout_memo::font_generation`]).
pub(super) fn truncate_to_fit_measured(
    backend: &mut dyn RenderBackend,
    s: &str,
    font_size: f32,
    weight: u16,
    max_w: f32,
) -> String {
    use std::cell::RefCell;
    use std::collections::HashMap;
    type Key = (String, u32, u16, u32);
    thread_local! {
        static MEMO: RefCell<(Option<u64>, HashMap<Key, String>)> =
            RefCell::new((None, HashMap::new()));
    }
    let Some(generation) = super::canvas_text_layout_memo::font_generation() else {
        return truncate_to_fit_measured_uncached(backend, s, font_size, weight, max_w);
    };
    let key = (s.to_owned(), font_size.to_bits(), weight, max_w.to_bits());
    let hit = MEMO.with(|memo| {
        let mut memo = memo.borrow_mut();
        if memo.0 != Some(generation) || memo.1.len() >= 4_096 {
            memo.0 = Some(generation);
            memo.1.clear();
        }
        memo.1.get(&key).cloned()
    });
    if let Some(display) = hit {
        return display;
    }
    let display = truncate_to_fit_measured_uncached(backend, s, font_size, weight, max_w);
    MEMO.with(|memo| memo.borrow_mut().1.insert(key, display.clone()));
    display
}

fn truncate_to_fit_measured_uncached(
    backend: &mut dyn RenderBackend,
    s: &str,
    font_size: f32,
    weight: u16,
    max_w: f32,
) -> String {
    let mut fits = |text: &str| measure_chrome_weighted(backend, text, font_size, weight) <= max_w;
    if fits(s) {
        return s.to_string();
    }
    if !fits("…") {
        return "…".to_string();
    }

    let mut boundaries: Vec<usize> = s.char_indices().map(|(byte, _)| byte).collect();
    boundaries.push(s.len());
    let mut low = 0;
    let mut high = boundaries.len() - 1;
    while low < high {
        let mid = (low + high).div_ceil(2);
        if fits(&format!("{}…", &s[..boundaries[mid]])) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    format!("{}…", &s[..boundaries[low]])
}

/// Paint `label` cut to `max_w`, its baseline centred on `row`.
pub(super) fn paint_row_label(
    cx: &mut PaintCx<'_>,
    label: &str,
    row: Rect,
    x: f32,
    max_w: f32,
    style: RowLabel,
) {
    let display = truncate_to_fit_measured(cx.backend, label, style.size, style.weight, max_w);
    paint_run(cx, &display, row, x, style);
}

/// How a row's text is painted.
#[derive(Debug, Clone, Copy)]
pub(super) struct RowLabel {
    pub size: f32,
    pub weight: u16,
    pub color: Color,
}

pub(super) fn paint_run(cx: &mut PaintCx<'_>, text: &str, row: Rect, x: f32, style: RowLabel) {
    let label = TextLayout::single_run(
        text,
        CHROME_FONT_FAMILY,
        style.size,
        style.color.to_jian(),
        Point2D::new(0.0, 0.0),
    )
    .with_font_weight(style.weight);
    let baseline = jian_widgets::centered_text_baseline_y(row, style.size);
    cx.backend.draw_text(&label, Point2D::new(x, baseline));
}

/// Left edge of what a row keeps free of its name: from the first action it
/// shows, or the trailing padding when it shows none.
pub(super) fn layer_action_gutter_left(
    row: Rect,
    (eye, lock): (bool, bool),
    m: LayerPanelMetrics,
) -> f32 {
    let (eye_slot, lock_slot) = layer_action_targets(row, m);
    if eye {
        eye_slot.origin.x
    } else if lock {
        lock_slot.origin.x
    } else {
        row.origin.x + row.size.x - ROW_TRAILING_PAD
    }
}

/// Clip for a layer row's content. The gutter of the eye and lock is kept
/// free only while they show; otherwise the name runs to the row's trailing
/// edge (#306).
pub(super) fn layer_content_clip(row: Rect, actions: (bool, bool), m: LayerPanelMetrics) -> Rect {
    let right = layer_action_gutter_left(row, actions, m);
    Rect {
        origin: row.origin,
        size: Point2D::new((right - row.origin.x).max(0.0), row.size.y),
    }
}

/// Room for the name that starts at `label_x` before the row is scrolled.
pub(super) fn layer_label_room(
    row: Rect,
    label_x: f32,
    horizontal_offset: f32,
    actions: (bool, bool),
    m: LayerPanelMetrics,
) -> f32 {
    (layer_action_gutter_left(row, actions, m) - (label_x - horizontal_offset)).max(0.0)
}

pub(super) fn paint_drag_ghost(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    ghost: &LayerItem,
    cursor_y: f32,
    panel_rect: Rect,
    metrics: LayerPanelMetrics,
) {
    let row = metrics.row_rect(
        panel_rect,
        cursor_y - metrics.layer_row_height / 2.0,
        metrics.layer_row_height,
    );
    let bg = Color {
        a: 0.55,
        ..theme.row_selected
    };
    cx.backend.fill_round_rect(row, metrics.row_radius, bg);
    let fg = Color {
        a: 0.85,
        ..theme.foreground
    };
    let resting = (false, false);
    cx.backend.save();
    cx.backend
        .clip_rect(layer_content_clip(row, resting, metrics));
    let indent = layer_indent(ghost.depth, row.size.x, metrics);
    draw_icon(
        cx.backend,
        ghost.icon,
        layer_node_icon(row, indent, metrics),
        metrics.icon_size,
        fg,
        1.4,
    );
    let label_x = layer_label_x(row, indent, metrics);
    let style = RowLabel {
        size: metrics.row_font,
        weight: ROW_WEIGHT,
        color: fg,
    };
    let room = layer_label_room(row, label_x, 0.0, resting, metrics);
    paint_row_label(cx, &ghost.label, row, label_x, room, style);
    cx.backend.restore();
}

/// Paint an inline rename input — flat input look (no boxed
/// background) with a subtle primary underline. Text editing,
/// selection, horizontal scroll, and caret blink are owned by
/// `TextInputView`.
pub(super) fn paint_rename_input(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    input: &TextInputState,
    row: Rect,
    (x, room): (f32, f32),
    now_ms: u64,
    metrics: LayerPanelMetrics,
) {
    if room <= 0.0 {
        return;
    }
    let rect = Rect::xywh(x - 2.0, row.origin.y, room + 4.0, row.size.y);
    paint_text_input_view_value(
        cx,
        theme,
        input,
        rect,
        metrics.row_font,
        2.0,
        jian_widgets::centered_text_baseline_y(row, metrics.row_font),
        now_ms,
    );
    // Subtle underline indicates edit mode without the heavy ring.
    let underline = Rect::xywh(
        rect.origin.x,
        rect.origin.y + rect.size.y - 1.0,
        rect.size.x,
        1.0,
    );
    cx.backend.fill_rect(underline, theme.primary);
}

/// A section's title and the button that ends its row.
pub(super) fn paint_section_header(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    panel: Rect,
    y: f32,
    label: &str,
    button: Icon,
    metrics: LayerPanelMetrics,
) {
    let target = header_button_target(panel, y, metrics);
    let x = panel.origin.x + metrics.header_pad_x;
    let style = RowLabel {
        size: metrics.header_font,
        weight: 600,
        color: theme.muted_foreground,
    };
    let row = Rect::xywh(x, y, 0.0, metrics.section_header_height);
    paint_row_label(cx, label, row, x, target.origin.x - x, style);
    let glyph = glyph_rect_in(target, HEADER_ICON);
    draw_icon(
        cx.backend,
        button,
        glyph.origin,
        HEADER_ICON,
        theme.muted_foreground,
        1.6,
    );
}
