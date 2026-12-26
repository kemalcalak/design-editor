//! The Home sidebar: brand, navigation, and the MCP status line at its
//! foot. In a narrow window it is a 64 px icon rail.

use super::copy::tr;
use super::icons::{draw_glyph, HomeGlyph};
use super::layout::NAV_PAD;
use super::paint::{baseline, draw_text_weighted};
use super::{HomeLayout, HomeSurface, SANS};
use crate::widgets::icons::Icon;
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};
use de_editor_core::HomeHit;

pub(super) const NAV: [(HomeHit, HomeGlyph, &str); 4] = [
    (
        HomeHit::NavRecents,
        HomeGlyph::Shared(Icon::Clock),
        "home.nav.recents",
    ),
    (
        HomeHit::NavSceneTemplates,
        HomeGlyph::Shared(Icon::LayoutGrid),
        "home.nav.templates",
    ),
    (
        HomeHit::NavDesignSystems,
        HomeGlyph::Shared(Icon::Component),
        "home.nav.designSystems",
    ),
    (
        HomeHit::NavSettings,
        HomeGlyph::Shared(Icon::Settings),
        "home.nav.settings",
    ),
];
const NAV_ICON: f32 = 15.0;
const NAV_TEXT_X: f32 = NAV_PAD + NAV_ICON + 9.0;
const DOT: f32 = 7.0;

pub(super) fn paint_sidebar(surface: &HomeSurface<'_>, cx: &mut PaintCx<'_>, layout: &HomeLayout) {
    let p = surface.palette;
    let side = layout.sidebar;
    let font = surface.ui.chrome_density.metrics().home_text_size;
    let brand_font = font + 0.5;
    cx.backend.fill_rect(side, p.surface);
    cx.backend.fill_rect(
        Rect::xywh(side.origin.x + side.size.x - 1.0, 0.0, 1.0, side.size.y),
        p.border,
    );

    // Brand: the logo, plus the wordmark beside it when there is room
    // for one.
    crate::widgets::design_editor_mark::paint_design_editor_mark(
        cx.backend,
        layout.brand_mark.origin,
        layout.brand_mark.size.x,
    );
    if !layout.rail {
        draw_text_weighted(
            cx,
            "Design Editor",
            SANS,
            brand_font,
            p.text,
            700,
            Point2D::new(
                layout.brand_mark.origin.x + 31.0,
                baseline(layout.brand_mark, brand_font),
            ),
        );
    }

    for (rect, (hit, glyph, key)) in layout.nav.into_iter().zip(NAV) {
        // Recents is where Home already is.
        let selected = hit == HomeHit::NavRecents;
        if selected {
            cx.backend.fill_round_rect(rect, 8.0, p.control());
        } else if surface.state.hover == Some(hit) {
            cx.backend.fill_round_rect(rect, 8.0, p.subtle);
        }
        let color = if selected { p.text } else { p.text_2 };
        let icon_x = if layout.rail {
            rect.origin.x + (rect.size.x - NAV_ICON) / 2.0
        } else {
            rect.origin.x + NAV_PAD
        };
        draw_glyph(
            cx.backend,
            glyph,
            Point2D::new(icon_x, rect.origin.y + (rect.size.y - NAV_ICON) / 2.0),
            NAV_ICON,
            color,
            1.75,
        );
        if !layout.rail {
            draw_text_weighted(
                cx,
                tr(surface.locale, key),
                SANS,
                font,
                color,
                if selected { 700 } else { 500 },
                Point2D::new(rect.origin.x + NAV_TEXT_X, baseline(rect, font)),
            );
        }
    }
    paint_mcp_status(surface, cx, layout, font - 1.0);
}

/// "● Claude Code connected": who is on the other end while the server runs,
/// else what the server does. The address and the setup are in the popover
/// it opens.
fn paint_mcp_status(
    surface: &HomeSurface<'_>,
    cx: &mut PaintCx<'_>,
    layout: &HomeLayout,
    font: f32,
) {
    let p = surface.palette;
    let row = layout.mcp_card;
    let active = surface.state.mcp_popover_open || surface.state.hover == Some(HomeHit::McpCard);
    if active {
        cx.backend.fill_round_rect(row, 8.0, p.subtle);
    }
    let dot_x = if layout.rail {
        row.origin.x + (row.size.x - DOT) / 2.0
    } else {
        row.origin.x + NAV_PAD
    };
    let dot = Rect::xywh(dot_x, row.origin.y + (row.size.y - DOT) / 2.0, DOT, DOT);
    cx.backend
        .fill_oval(dot, if surface.mcp.running { p.ok } else { p.text_3 });
    if layout.rail {
        return;
    }
    let label = match &surface.mcp.client {
        Some(name) if surface.mcp.running => {
            tr(surface.locale, "home.mcp.connected").replace("{{name}}", name)
        }
        _ if surface.mcp.running => tr(surface.locale, "home.mcp.running").to_string(),
        _ => tr(surface.locale, "home.mcp.stopped").to_string(),
    };
    let x = dot_x + DOT + 7.0;
    let room = row.origin.x + row.size.x - NAV_PAD - x;
    let label = LabelWidths::measuring(cx.backend).fit(&label, room, font, SANS, 600);
    draw_text_weighted(
        cx,
        &label,
        SANS,
        font,
        if active { p.text } else { p.text_2 },
        600,
        Point2D::new(x, baseline(row, font)),
    );
}
