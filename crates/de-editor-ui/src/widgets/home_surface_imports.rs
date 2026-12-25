//! The four import links under the composer: Figma, a pen.dev design, a
//! saved web page, and recreating a screenshot.

use super::copy::tr;
use super::icons::{draw_glyph, HomeGlyph};
use super::layout::{
    IMPORT_FONT, IMPORT_ICON, IMPORT_ICON_GAP, IMPORT_KEYS, IMPORT_PAD, IMPORT_WEIGHT,
};
use super::paint::{baseline, draw_text_weighted};
use super::{HomeLayout, HomeSurface, SANS};
use crate::widgets::icons::Icon;
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::PaintCx;
use crate::Point2D;
use de_editor_core::HomeHit;

/// In the order of [`IMPORT_KEYS`].
pub(super) const LINKS: [(HomeHit, HomeGlyph); 4] = [
    (HomeHit::ImportFigma, HomeGlyph::Shared(Icon::Download)),
    (HomeHit::ImportPenDev, HomeGlyph::Shared(Icon::Download)),
    (HomeHit::ImportWeb, HomeGlyph::Shared(Icon::Globe)),
    (HomeHit::ImportScreenshot, HomeGlyph::Shared(Icon::Maximize)),
];

pub(super) fn paint_imports(surface: &HomeSurface<'_>, cx: &mut PaintCx<'_>, layout: &HomeLayout) {
    let p = surface.palette;
    for ((rect, (hit, glyph)), key) in layout.imports.into_iter().zip(LINKS).zip(IMPORT_KEYS) {
        let hovered = surface.state.hover == Some(hit);
        if hovered {
            cx.backend.fill_round_rect(rect, 7.0, p.control());
        }
        let ink = if hovered { p.text } else { p.text_2 };
        let x = rect.origin.x + IMPORT_PAD;
        let icon_y = rect.origin.y + (rect.size.y - IMPORT_ICON) / 2.0;
        draw_glyph(
            cx.backend,
            glyph,
            Point2D::new(x, icon_y),
            IMPORT_ICON,
            ink,
            1.75,
        );
        let text_x = x + IMPORT_ICON + IMPORT_ICON_GAP;
        let room = rect.origin.x + rect.size.x - IMPORT_PAD - text_x;
        let label = LabelWidths::measuring(cx.backend).fit(
            tr(surface.locale, key),
            room,
            IMPORT_FONT,
            SANS,
            IMPORT_WEIGHT,
        );
        draw_text_weighted(
            cx,
            &label,
            SANS,
            IMPORT_FONT,
            ink,
            IMPORT_WEIGHT,
            Point2D::new(text_x, baseline(rect, IMPORT_FONT)),
        );
    }
}

#[cfg(test)]
#[path = "home_surface_imports_tests.rs"]
mod tests;
