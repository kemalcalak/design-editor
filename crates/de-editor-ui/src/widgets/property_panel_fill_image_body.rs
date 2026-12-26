use crate::theme::Theme;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel::NodeSnapshot;
use crate::widgets::property_panel_image_preview::paint_image_preview;
use crate::widgets::property_panel_inputs::{input_height, input_radius, pad_x};
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout};

pub(super) fn paint_fill_image_body(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    locale: de_editor_core::Locale,
    x: f32,
    y: f32,
    width: f32,
) {
    let usable_w = width - pad_x() * 2.0;
    let row = Rect {
        origin: Point2D::new(x + pad_x(), y),
        size: Point2D::new(usable_w, input_height()),
    };
    cx.backend.fill_round_rect(row, input_radius(), theme.muted);
    cx.backend
        .stroke_round_rect(row, input_radius(), theme.border, 1.0);
    let summary = snapshot.image_fill.as_ref();
    let thumbnail = Rect {
        origin: Point2D::new(row.origin.x + 6.0, row.origin.y + row.size.y / 2.0 - 9.0),
        size: Point2D::new(20.0, 20.0),
    };
    let painted_thumbnail = summary
        .and_then(|summary| {
            summary
                .image_url
                .as_deref()
                .map(|src| paint_image_preview(cx, thumbnail, src, summary))
        })
        .unwrap_or(false);
    if !painted_thumbnail {
        draw_icon(
            cx.backend,
            Icon::ImagePlus,
            Point2D::new(row.origin.x + 6.0, row.origin.y + row.size.y / 2.0 - 9.0),
            18.0,
            theme.muted_foreground,
            1.4,
        );
    }
    let label_key = summary
        .map(|summary| summary.mode.label_key())
        .unwrap_or("fill.title");
    let label = TextLayout::single_run(
        de_i18n::translate(locale, label_key),
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        12.0,
        (theme.foreground).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend.draw_text(
        &label,
        Point2D::new(row.origin.x + 30.0, row.origin.y + row.size.y / 2.0 + 5.0),
    );
}
