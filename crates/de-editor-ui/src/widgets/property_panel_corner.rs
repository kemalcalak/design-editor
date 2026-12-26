//! Per-corner radii of the Appearance section: which field is which corner,
//! and the toggle's tooltip.

use crate::theme::Theme;
use crate::widgets::text_metrics;
use crate::widgets::{tooltip, PaintCx};
use crate::Rect;
use de_editor_core::PropertyFocus;

/// The corner fields in reading order, two to a row.
pub const CORNERS: [(PropertyFocus, &str); 4] = [
    (PropertyFocus::CornerTL, "TL"),
    (PropertyFocus::CornerTR, "TR"),
    (PropertyFocus::CornerBL, "BL"),
    (PropertyFocus::CornerBR, "BR"),
];

pub fn radii_are_uniform(radii: [f32; 4]) -> bool {
    radii
        .iter()
        .all(|value| (*value - radii[0]).abs() < f32::EPSILON)
}

pub fn value_for_focus(radii: [f32; 4], focus: PropertyFocus) -> Option<f32> {
    match focus {
        PropertyFocus::CornerTL => Some(radii[0]),
        PropertyFocus::CornerTR => Some(radii[1]),
        PropertyFocus::CornerBR => Some(radii[2]),
        PropertyFocus::CornerBL => Some(radii[3]),
        _ => None,
    }
}

/// Corner-editor tooltip: right-aligned on the anchor and sitting above
/// it, which is this widget's own placement rule (the shared
/// [`tooltip`] module's `Above` centres instead). Only the surface
/// chrome is shared; the rect and the 15 px baseline stay local so
/// single-sourcing the look cannot move these pixels.
pub fn paint_tooltip(cx: &mut PaintCx<'_>, theme: &Theme, anchor: Rect, label: &str) {
    let width = text_metrics::measure_chrome(cx.backend, label, tooltip::TOOLTIP_FONT_SIZE)
        + tooltip::TOOLTIP_PAD_X * 2.0;
    let rect = Rect::xywh(
        anchor.origin.x + anchor.size.x - width,
        anchor.origin.y - 25.0,
        width,
        tooltip::TOOLTIP_HEIGHT,
    );
    tooltip::paint_tooltip_frame(cx, theme, rect, label, None, rect.origin.y + 15.0);
}
