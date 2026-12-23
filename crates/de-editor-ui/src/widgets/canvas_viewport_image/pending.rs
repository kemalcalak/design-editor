//! What paints while an image's full raster is not ready: the blur-up
//! thumbnail (#486), the placeholder art, or nothing.

use super::picture_glyph::paint_picture_glyph;
use crate::layout_scene::{SceneImageFit, SceneNode};
use crate::widgets::PaintCx;
use crate::{Color, ImageBlendMode, Point2D, Rect};
use std::cell::Cell;
use std::sync::Arc;

/// Longest thumbnail edge the backends accept; a larger one is silently
/// not drawn, so it counts as no thumbnail.
const THUMB_MAX_EDGE: u32 = 32;

/// What an image without a ready raster shows when it has no usable
/// thumbnail.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum NoThumb {
    /// Standalone image node: its grey fill, a dashed border and a glyph.
    Placeholder,
    /// Image fill layer: transparent, so lower layers stay visible.
    Transparent,
}

thread_local! {
    static MASK_SOURCE: Cell<bool> = const { Cell::new(false) };
}

/// Run `paint` as a mask source: an image that is not ready contributes no
/// coverage at all, neither thumbnail nor placeholder art.
pub(in crate::widgets) fn as_mask_source<R>(paint: impl FnOnce() -> R) -> R {
    // Restored on drop so a panicking paint cannot leave the flag set.
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            MASK_SOURCE.with(|flag| flag.set(self.0));
        }
    }
    let _restore = Restore(MASK_SOURCE.with(|flag| flag.replace(true)));
    paint()
}

pub(super) struct Thumb {
    jpeg: Arc<[u8]>,
    /// Where it lands: the same area the sharp raster will cover.
    dst: Rect,
}

/// What to paint for an image that is not ready, or `None` to paint nothing
/// (not even the outline).
pub(super) enum Pending {
    Thumb(Thumb),
    Placeholder,
}

pub(super) fn pending_art(
    id: u64,
    node: &SceneNode,
    world_rect: Rect,
    no_thumb: NoThumb,
) -> Option<Pending> {
    if MASK_SOURCE.with(Cell::get) {
        return None;
    }
    match usable_thumb(id, node, world_rect) {
        Some(thumb) => Some(Pending::Thumb(thumb)),
        None => (no_thumb == NoThumb::Placeholder).then_some(Pending::Placeholder),
    }
}

/// The registered thumbnail, if its header gives a size the backends accept.
///
/// Fit letterboxes, so the destination is the contained rect. Every other
/// mode covers the whole node: Fill / Crop do so for the sharp raster too,
/// while Stretch, Tile and an authored image transform cannot be reproduced
/// by the thumbnail draw (it only cover-scales), so a covering preview of the
/// source stands in until the raster lands.
fn usable_thumb(id: u64, node: &SceneNode, world_rect: Rect) -> Option<Thumb> {
    let jpeg = jian_ops_schema::image_thumbs::thumb_for(id)?;
    let (width, height) = de_util::encoded_image_dimensions(&jpeg)?;
    if width > THUMB_MAX_EDGE || height > THUMB_MAX_EDGE {
        return None;
    }
    // An image transform overrides the fit mode when the raster draws.
    let dst = if node.image_fit == SceneImageFit::Fit && node.image_transform.is_none() {
        contain_rect(world_rect, width as f32, height as f32)
    } else {
        world_rect
    };
    Some(Thumb { jpeg, dst })
}

/// Aspect-contain `width × height` inside `outer`, centred.
fn contain_rect(outer: Rect, width: f32, height: f32) -> Rect {
    let scale = (outer.size.x / width).min(outer.size.y / height);
    let size = Point2D::new(width * scale, height * scale);
    Rect {
        origin: Point2D::new(
            outer.origin.x + (outer.size.x - size.x) / 2.0,
            outer.origin.y + (outer.size.y - size.y) / 2.0,
        ),
        size,
    }
}

/// Paint `art` inside the image node's authored corners.
pub(super) fn paint_pending(
    cx: &mut PaintCx<'_>,
    node: &SceneNode,
    world_rect: Rect,
    zoom: f32,
    id: u64,
    art: Pending,
) {
    let (r, per_corner) = crate::widgets::canvas_viewport_corner_path::box_fill_radii(node, zoom);
    let clipped = per_corner.is_some() || r > 0.0;
    if let Some(radii) = per_corner {
        cx.backend.save();
        cx.backend.clip_round_rect_per_corner(world_rect, radii);
    } else if clipped {
        cx.backend.save();
        cx.backend.clip_round_rect(world_rect, r);
    }
    match art {
        Pending::Thumb(thumb) => {
            // The fill goes underneath: a backend without thumbnail support
            // (web) must not leave the node blank. It already carries the
            // node opacity, so only the thumbnail gets a layer for it.
            if let Some(fill) = node.fill {
                cx.backend.fill_rect(thumb.dst, fill);
            }
            let dimmed = node.opacity < 1.0;
            if dimmed {
                cx.backend
                    .push_composite_layer(thumb.dst, node.opacity, ImageBlendMode::Normal);
            }
            cx.backend.draw_image_thumb(thumb.dst, id, &thumb.jpeg);
            if dimmed {
                cx.backend.restore();
            }
        }
        Pending::Placeholder => paint_placeholder(cx, node, world_rect, r, per_corner),
    }
    if clipped {
        cx.backend.restore();
    }
}

/// Missing / undecodable / still-fetching source with no thumbnail: the node
/// fill, a dashed border and a centred picture glyph, so the node reads as
/// "image placeholder", not a plain grey box. Also the terminal look for a
/// FAILED image search (`placeholder://` sentinel src). The art adapts to the
/// slot's own fill: a readable mid-grey on light slots, a lifted grey on dark
/// ones (one fixed grey was invisible on dark designs).
fn paint_placeholder(
    cx: &mut PaintCx<'_>,
    node: &SceneNode,
    world_rect: Rect,
    r: f32,
    per_corner: Option<[f32; 4]>,
) {
    if let Some(fill) = node.fill {
        if let Some(radii) = per_corner {
            cx.backend
                .fill_round_rect_per_corner(world_rect, radii, fill);
        } else if r > 0.0 {
            cx.backend.fill_round_rect(world_rect, r, fill);
        } else {
            cx.backend.fill_rect(world_rect, fill);
        }
    }
    let luminance = node
        .fill
        .map(|fill| 0.299 * fill.r + 0.587 * fill.g + 0.114 * fill.b)
        .unwrap_or(0.9);
    let placeholder = if luminance >= 0.5 {
        Color {
            r: 0.45,
            g: 0.48,
            b: 0.53,
            a: 1.0,
        }
    } else {
        Color {
            r: 0.55,
            g: 0.58,
            b: 0.64,
            a: 1.0,
        }
    };
    crate::widgets::canvas_viewport::paint_dashed_rect(cx, world_rect, placeholder, 1.0);
    paint_picture_glyph(cx, world_rect, placeholder);
}
