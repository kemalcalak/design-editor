//! The right panel's pinned header (#30), replacing the Design / Code tab
//! strip. In Design it names the selection: an accent kind glyph, the
//! node's name, and its kind on the right. In the Code view (opened by
//! the canvas `</>` button or a Code chip) it reads "Code" with a close
//! button that returns to Design.
//!
//! Its band is [`panel_header_height`] tall, the same step every section
//! y-walk starts with, so paint and hit-test stay aligned.

use de_editor_core::PropertyTab;

use crate::theme::Theme;
use crate::widgets::chrome_density::metrics;
use crate::widgets::home_surface::HomePalette;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel_inputs::{pad_x, panel_header_height};
use crate::widgets::property_panel_sections::PropertyLabels;
use crate::widgets::property_panel_snapshot::NodeSnapshot;
use crate::widgets::text_metrics;
use crate::widgets::PaintCx;
use crate::{Color, Point2D, Rect, TextLayout};

const ICON_GAP: f32 = 7.0;
const CLOSE: f32 = 24.0;

/// What the header shows.
pub enum PanelHeader<'a> {
    Node {
        icon: Icon,
        accent: Color,
        title: &'a str,
        kind: &'a str,
        /// Paint the Create component button at the right edge (#83).
        create_component: bool,
    },
    Code {
        title: &'a str,
    },
}

/// The header for a selection: the layer rail's glyph, in the
/// component colour for components and instances (their diamond) and quiet
/// otherwise.
pub fn node_header<'a>(
    theme: &Theme,
    snapshot: &'a NodeSnapshot,
    labels: &PropertyLabels,
    create_component: bool,
) -> PanelHeader<'a> {
    // An instance's own type is its component's, which says less than what
    // it is.
    let component = HomePalette::of_theme(theme).component;
    let (accent, kind) = if snapshot.is_reusable {
        (component, labels.component)
    } else if snapshot.is_instance {
        (component, labels.instance)
    } else {
        (theme.muted_foreground, snapshot.kind.as_str())
    };
    let title = if snapshot.name.is_empty() {
        snapshot.kind.as_str()
    } else {
        snapshot.name.as_str()
    };
    PanelHeader::Node {
        icon: if snapshot.is_instance {
            Icon::Component
        } else {
            snapshot.kind_icon
        },
        accent,
        title,
        kind,
        create_component,
    }
}

/// The band itself.
pub fn header_rect(panel_rect: Rect) -> Rect {
    Rect {
        origin: panel_rect.origin,
        size: Point2D::new(panel_rect.size.x, panel_header_height()),
    }
}

/// The Code view's close button.
pub fn close_rect(panel_rect: Rect) -> Rect {
    Rect {
        origin: Point2D::new(
            panel_rect.origin.x + panel_rect.size.x - pad_x() + 4.0 - CLOSE,
            panel_rect.origin.y + (panel_header_height() - CLOSE) / 2.0,
        ),
        size: Point2D::new(CLOSE, CLOSE),
    }
}

/// The header's Create component button, right-aligned in the band.
pub fn create_component_rect(panel_rect: Rect) -> Rect {
    close_rect(panel_rect)
}

/// The tab a press on the header switches to: only the Code view's close
/// button does anything, and it goes back to Design.
pub fn header_hit(tab: PropertyTab, panel_rect: Rect, point: Point2D) -> Option<PropertyTab> {
    (tab == PropertyTab::Code && close_rect(panel_rect).contains(point))
        .then_some(PropertyTab::Design)
}

/// Paint the header band, its bottom rule included.
pub fn paint_panel_header(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    panel_rect: Rect,
    header: &PanelHeader<'_>,
    close_hovered: bool,
) {
    let band = header_rect(panel_rect);
    let title_font = metrics().panel_title_size;
    let kind_font = metrics().panel_caption_size;
    let icon_size = metrics().panel_icon_size;
    let x = band.origin.x + pad_x();
    let right = band.origin.x + band.size.x - pad_x();
    match header {
        PanelHeader::Node {
            icon,
            accent,
            title,
            kind,
            create_component,
        } => {
            draw_icon(
                cx.backend,
                *icon,
                Point2D::new(x, band.origin.y + (band.size.y - icon_size) / 2.0),
                icon_size,
                *accent,
                1.6,
            );
            let right = if *create_component {
                let button = create_component_rect(panel_rect);
                draw_icon(
                    cx.backend,
                    Icon::Component,
                    Point2D::new(button.origin.x + 4.0, button.origin.y + 4.0),
                    CLOSE - 8.0,
                    theme.muted_foreground,
                    1.6,
                );
                button.origin.x - ICON_GAP
            } else {
                right
            };
            let kind_w = text_metrics::measure_chrome(cx.backend, kind, kind_font);
            text(
                cx,
                kind,
                right - kind_w,
                band,
                kind_font,
                400,
                theme.muted_subtle,
            );
            let title_x = x + icon_size + ICON_GAP;
            let title = text_metrics::fit_chrome_weighted(
                cx.backend,
                title,
                (right - kind_w - ICON_GAP - title_x).max(0.0),
                title_font,
                700,
            );
            text(cx, &title, title_x, band, title_font, 700, theme.foreground);
        }
        PanelHeader::Code { title } => {
            text(cx, title, x, band, title_font, 600, theme.foreground);
            let close = close_rect(panel_rect);
            if close_hovered {
                cx.backend.fill_round_rect(close, 6.0, theme.button_hover);
            }
            draw_icon(
                cx.backend,
                Icon::Close,
                Point2D::new(close.origin.x + 4.0, close.origin.y + 4.0),
                CLOSE - 8.0,
                if close_hovered {
                    theme.foreground
                } else {
                    theme.muted_foreground
                },
                1.6,
            );
        }
    }
    cx.backend.fill_rect(
        Rect {
            origin: Point2D::new(band.origin.x, band.origin.y + band.size.y - 1.0),
            size: Point2D::new(band.size.x, 1.0),
        },
        theme.border,
    );
}

fn text(cx: &mut PaintCx<'_>, s: &str, x: f32, band: Rect, size: f32, weight: u16, color: Color) {
    if s.is_empty() {
        return;
    }
    cx.backend.draw_text(
        &TextLayout::single_run(
            s,
            text_metrics::CHROME_FONT_FAMILY,
            size,
            color.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(weight),
        Point2D::new(x, jian_widgets::centered_text_baseline_y(band, size)),
    );
}

#[cfg(test)]
#[path = "property_panel_header_tests.rs"]
mod property_panel_header_tests;
