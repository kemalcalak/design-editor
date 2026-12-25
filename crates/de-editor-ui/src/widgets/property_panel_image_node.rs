//! Image-node specific section for the native property panel.
//!
//! Port of `apps/web/src/components/panels/image-section.tsx`:
//! thumbnail + fit-mode row (opens the image editor popover), the
//! local-asset warning row with Relink, and the Search / Generate
//! buttons whose popovers live in `property_panel_image_assets.rs`.

use crate::theme::Theme;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel::{NodeSnapshot, PropertyPanelAction};
use crate::widgets::property_panel_image_assets::{
    image_button_h, ImageAssetWarning, IMAGE_ROW_GAP, IMAGE_WARNING_H,
};
use crate::widgets::property_panel_image_popovers::warning_colors;
use crate::widgets::property_panel_image_preview::paint_image_preview;
use crate::widgets::property_panel_inputs::{
    input_height, input_radius, pad_x, paint_section_divider, paint_section_label, section_bottom,
    section_gap,
};
use crate::widgets::text_metrics;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout};

/// Host capability: the Search / Generate buttons drive the image
/// search + generation sessions that only the desktop host executes
/// (`image_search_session.rs` / `image_generate_host.rs`). The web
/// host has no drain for them — hide the buttons there instead of
/// painting dead UI (same pattern as `GIT_BUTTON_AVAILABLE`).
pub(super) const IMAGE_REMOTE_ACTIONS_AVAILABLE: bool = !cfg!(target_arch = "wasm32");

/// Total height the image section consumes BEFORE the trailing
/// `section_gap()` the walkers add — header + thumb row + optional
/// warning + buttons row + the space above the divider.
pub fn image_section_height(has_warning: bool) -> f32 {
    image_section_height_with_video(has_warning, false)
}

/// Total height of the image section including its Add/Remove video action.
pub fn image_section_height_with_video(has_warning: bool, _has_video: bool) -> f32 {
    let warning = if has_warning {
        IMAGE_ROW_GAP + IMAGE_WARNING_H
    } else {
        0.0
    };
    let buttons = if IMAGE_REMOTE_ACTIONS_AVAILABLE {
        IMAGE_ROW_GAP + image_button_h()
    } else {
        0.0
    };
    let video_action = IMAGE_ROW_GAP + image_button_h();
    crate::widgets::property_panel_inputs::section_header_height()
        + input_height()
        + warning
        + buttons
        + video_action
        + section_bottom()
}

/// Push the section's clickable rects onto the walker output. `y` is
/// the section top (matches `paint_image_node_section`'s `y`).
pub fn push_image_action_rects(
    out: &mut Vec<(PropertyPanelAction, Rect)>,
    x0: f32,
    y: f32,
    w: f32,
    has_warning: bool,
) {
    push_image_action_rects_with_video(out, x0, y, w, has_warning, false);
}

/// Push image-section actions, including the Add/Remove video action.
pub fn push_image_action_rects_with_video(
    out: &mut Vec<(PropertyPanelAction, Rect)>,
    x0: f32,
    y: f32,
    w: f32,
    has_warning: bool,
    has_video: bool,
) {
    let usable_w = w - pad_x() * 2.0;
    let mut y = y + crate::widgets::property_panel_inputs::section_header_height();
    out.push((
        PropertyPanelAction::ToggleImageFillPopover,
        Rect {
            origin: Point2D::new(x0 + pad_x(), y),
            size: Point2D::new(usable_w, input_height()),
        },
    ));
    y += input_height();
    if has_warning {
        y += IMAGE_ROW_GAP;
        // Relink button on the warning row's right edge (TS h-6 px-2
        // outline button). The warning row only paints when a host
        // asset check flagged the src, which implies a host that can
        // pop a relink dialog.
        out.push((
            PropertyPanelAction::RelinkImage,
            Rect {
                origin: Point2D::new(x0 + pad_x() + usable_w - 50.0, y + 8.0),
                size: Point2D::new(44.0, 24.0),
            },
        ));
        y += IMAGE_WARNING_H;
    }
    if IMAGE_REMOTE_ACTIONS_AVAILABLE {
        y += IMAGE_ROW_GAP;
        let half_w = (usable_w - 4.0) / 2.0;
        out.push((
            PropertyPanelAction::ToggleImageSearchPopover,
            Rect {
                origin: Point2D::new(x0 + pad_x(), y),
                size: Point2D::new(half_w, image_button_h()),
            },
        ));
        out.push((
            PropertyPanelAction::ToggleImageGeneratePopover,
            Rect {
                origin: Point2D::new(x0 + pad_x() + half_w + 4.0, y),
                size: Point2D::new(half_w, image_button_h()),
            },
        ));
        y += image_button_h();
    }
    y += IMAGE_ROW_GAP;
    out.push((
        if has_video {
            PropertyPanelAction::RemoveVideo
        } else {
            PropertyPanelAction::AddVideo
        },
        Rect {
            origin: Point2D::new(x0 + pad_x(), y),
            size: Point2D::new(usable_w, image_button_h()),
        },
    ));
}

#[allow(clippy::too_many_arguments)]
pub fn paint_image_node_section(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    warning: Option<&ImageAssetWarning>,
    locale: de_editor_core::Locale,
    x: f32,
    y: f32,
    width: f32,
) -> f32 {
    let mut y = paint_section_label(
        cx,
        theme,
        de_i18n::translate(locale, "image.title"),
        x,
        y,
        width,
    );
    let usable_w = width - pad_x() * 2.0;
    let row = Rect {
        origin: Point2D::new(x + pad_x(), y),
        size: Point2D::new(usable_w, input_height()),
    };
    cx.backend.fill_round_rect(row, input_radius(), theme.muted);
    cx.backend
        .stroke_round_rect(row, input_radius(), theme.border, 1.0);

    let summary = snapshot.image_fill.as_ref();
    let thumb = Rect {
        origin: Point2D::new(row.origin.x + 6.0, row.origin.y + row.size.y / 2.0 - 9.0),
        size: Point2D::new(20.0, 20.0),
    };
    let painted = summary
        .and_then(|summary| {
            summary
                .image_url
                .as_deref()
                .map(|src| paint_image_preview(cx, thumb, src, summary))
        })
        .unwrap_or(false);
    if !painted {
        draw_icon(
            cx.backend,
            Icon::ImagePlus,
            Point2D::new(thumb.origin.x, thumb.origin.y),
            18.0,
            theme.muted_foreground,
            1.4,
        );
    }
    let label_key = summary
        .map(|summary| summary.mode.label_key())
        .unwrap_or("image.fill");
    let label = TextLayout::single_run(
        de_i18n::translate(locale, label_key),
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        12.0,
        (theme.foreground).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend.draw_text(
        &label,
        Point2D::new(row.origin.x + 32.0, row.origin.y + row.size.y / 2.0 + 5.0),
    );
    y += input_height();

    if let Some(warning) = warning {
        y += IMAGE_ROW_GAP;
        y = paint_warning_row(cx, theme, warning, x, y, width);
    }

    // Search / Generate buttons (TS outline buttons, flex-1 h-7) —
    // desktop-only, mirrored by `image_section_height` /
    // `push_image_action_rects` so paint + hit-test stay in sync.
    if IMAGE_REMOTE_ACTIONS_AVAILABLE {
        y += IMAGE_ROW_GAP;
        let half_w = (usable_w - 4.0) / 2.0;
        paint_outline_button(
            cx,
            theme,
            Rect {
                origin: Point2D::new(x + pad_x(), y),
                size: Point2D::new(half_w, image_button_h()),
            },
            Icon::Search,
            de_i18n::translate(locale, "common.search"),
        );
        paint_outline_button(
            cx,
            theme,
            Rect {
                origin: Point2D::new(x + pad_x() + half_w + 4.0, y),
                size: Point2D::new(half_w, image_button_h()),
            },
            Icon::Sparkles,
            de_i18n::translate(locale, "common.generate"),
        );
        y += image_button_h();
    }
    y += IMAGE_ROW_GAP;
    paint_outline_button(
        cx,
        theme,
        Rect {
            origin: Point2D::new(x + pad_x(), y),
            size: Point2D::new(usable_w, image_button_h()),
        },
        if snapshot.video.is_some() {
            Icon::Trash
        } else {
            Icon::Video
        },
        if snapshot.video.is_some() {
            de_i18n::translate(locale, "video.remove")
        } else {
            de_i18n::translate(locale, "video.add")
        },
    );
    y += image_button_h();
    y += section_bottom();
    paint_section_divider(cx, theme, x, y, width);
    y + section_gap()
}

fn paint_warning_row(
    cx: &mut PaintCx<'_>,
    _theme: &Theme,
    warning: &ImageAssetWarning,
    x: f32,
    y: f32,
    width: f32,
) -> f32 {
    let usable_w = width - pad_x() * 2.0;
    let row = Rect {
        origin: Point2D::new(x + pad_x(), y),
        size: Point2D::new(usable_w, IMAGE_WARNING_H),
    };
    let (border, bg, icon, text) = warning_colors();
    cx.backend.fill_round_rect(row, 6.0, bg);
    cx.backend.stroke_round_rect(row, 6.0, border, 1.0);
    draw_icon(
        cx.backend,
        Icon::AlertTriangle,
        Point2D::new(row.origin.x + 8.0, row.origin.y + 8.0),
        14.0,
        icon,
        1.5,
    );
    let message = TextLayout::single_run(
        warning.message,
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        10.0,
        (text).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend.draw_text(
        &message,
        Point2D::new(row.origin.x + 28.0, row.origin.y + 16.0),
    );
    // Asset path line — dimmer, truncated to the row (TS break-all
    // wraps; we keep one line, see module divergence note).
    let mut path_color = text;
    path_color.a = 0.8;
    let path = TextLayout::single_run(
        &warning.asset_path,
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        9.0,
        (path_color).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend.save();
    cx.backend.clip_rect(Rect {
        origin: Point2D::new(row.origin.x + 28.0, row.origin.y + 20.0),
        size: Point2D::new(usable_w - 28.0 - 56.0, 16.0),
    });
    cx.backend.draw_text(
        &path,
        Point2D::new(row.origin.x + 28.0, row.origin.y + 31.0),
    );
    cx.backend.restore();
    // Relink button — right edge (rect mirrors push_image_action_rects).
    let btn = Rect {
        origin: Point2D::new(row.origin.x + usable_w - 50.0, row.origin.y + 8.0),
        size: Point2D::new(44.0, 24.0),
    };
    cx.backend.stroke_round_rect(btn, 5.0, border, 1.0);
    let relink = TextLayout::single_run(
        "Relink",
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        9.0,
        (text).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    let w = text_metrics::measure_chrome(cx.backend, "Relink", 9.0);
    cx.backend.draw_text(
        &relink,
        Point2D::new(
            btn.origin.x + (btn.size.x - w) / 2.0,
            btn.origin.y + btn.size.y / 2.0 + 3.0,
        ),
    );
    y + IMAGE_WARNING_H
}

fn paint_outline_button(cx: &mut PaintCx<'_>, theme: &Theme, rect: Rect, icon: Icon, label: &str) {
    cx.backend.fill_round_rect(rect, 6.0, theme.card);
    cx.backend.stroke_round_rect(rect, 6.0, theme.border, 1.0);
    let label_w = text_metrics::measure_chrome(cx.backend, label, 11.0);
    let start_x = rect.origin.x + (rect.size.x - label_w - 17.0) / 2.0;
    draw_icon(
        cx.backend,
        icon,
        Point2D::new(start_x, rect.origin.y + rect.size.y / 2.0 - 7.0),
        13.0,
        theme.foreground,
        1.5,
    );
    let layout = TextLayout::single_run(
        label,
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        11.0,
        (theme.foreground).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend.draw_text(
        &layout,
        Point2D::new(start_x + 17.0, rect.origin.y + rect.size.y / 2.0 + 4.0),
    );
}
