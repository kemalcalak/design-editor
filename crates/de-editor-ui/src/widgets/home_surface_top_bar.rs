//! Home's top bar: the language button and the Open file / New file pair.
//! It is opaque so the column scrolls under it.

use super::copy::tr;
use super::layout::{button_font, BUTTON_WEIGHT};
use super::paint::{baseline, draw_text_weighted};
use super::{HomeLayout, HomeSurface, SANS};
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::PaintCx;
use crate::Point2D;
use de_editor_core::HomeHit;

pub(super) fn paint_top_bar(surface: &HomeSurface<'_>, cx: &mut PaintCx<'_>, layout: &HomeLayout) {
    let p = surface.palette;
    let bar = layout.top_bar;
    cx.backend.fill_rect(bar, p.bg);
    // Language: globe + short code + chevron, opening the shared picker.
    let locale = layout.locale_button;
    let active = surface.ui.locale_picker.open || surface.state.hover == Some(HomeHit::Locale);
    if active {
        cx.backend.fill_round_rect(locale, 7.0, p.control());
    }
    let ink = if active { p.text } else { p.text_2 };
    draw_icon(
        cx.backend,
        Icon::Globe,
        Point2D::new(
            locale.origin.x + 10.0,
            locale.origin.y + (locale.size.y - 16.0) / 2.0,
        ),
        16.0,
        ink,
        1.6,
    );
    draw_text_weighted(
        cx,
        &super::layout::locale_code(surface.locale),
        SANS,
        12.0,
        ink,
        600,
        Point2D::new(locale.origin.x + 32.0, baseline(locale, 12.0)),
    );
    draw_icon(
        cx.backend,
        Icon::ChevronDown,
        Point2D::new(
            locale.origin.x + locale.size.x - 20.0,
            locale.origin.y + (locale.size.y - 12.0) / 2.0,
        ),
        12.0,
        p.text_3,
        1.6,
    );

    // Open file is quiet until the pointer is on it; New file has a ground.
    let font = button_font(surface.ui.chrome_density.metrics());
    let buttons = [
        (
            layout.open_file,
            HomeHit::OpenFile,
            Icon::FolderOpen,
            "home.top.openFile",
        ),
        (
            layout.new_file,
            HomeHit::NewFile,
            Icon::Plus,
            "home.top.newFile",
        ),
    ];
    for (rect, hit, icon, key) in buttons {
        let grounded = hit == HomeHit::NewFile;
        let active = [surface.state.pressed, surface.state.hover].contains(&Some(hit));
        if grounded || active {
            cx.backend.fill_round_rect(rect, 7.0, p.control());
        }
        if grounded && active {
            cx.backend.fill_round_rect(rect, 7.0, p.hover);
        }
        let ink = if grounded || active { p.text } else { p.text_2 };
        draw_icon(
            cx.backend,
            icon,
            Point2D::new(
                rect.origin.x + 10.0,
                rect.origin.y + (rect.size.y - 14.0) / 2.0,
            ),
            14.0,
            ink,
            1.75,
        );
        draw_text_weighted(
            cx,
            tr(surface.locale, key),
            SANS,
            font,
            ink,
            BUTTON_WEIGHT,
            Point2D::new(rect.origin.x + 30.0, baseline(rect, font)),
        );
    }
}
