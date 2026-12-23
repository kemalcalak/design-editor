//! A painted raster on its way to a file, detached from the thread that
//! painted it.
//!
//! Painting needs the calling thread's `NativeBackend` and the
//! process-wide font lock; compressing the result needs neither and takes
//! most of an export. A batch export paints frame by frame and hands each
//! [`RasterPixels`] to another thread to encode.

use crate::{
    clamp_scale, encode_image, node_painted_bounds, paint_node, paint_raster_surface, ExportError,
    RasterFormat, MARGIN,
};
use de_editor_ui::layout_scene::LayoutScene;

/// Pixels of one painted node. The image is the painted surface's own
/// buffer: it is immutable and reference counted, so it changes threads
/// without a copy.
pub struct RasterPixels {
    image: skia_safe::Image,
    format: RasterFormat,
}

impl RasterPixels {
    /// Memory the pixels hold.
    pub fn byte_len(&self) -> usize {
        self.image.image_info().compute_min_byte_size()
    }

    /// The encoded file, byte for byte what
    /// [`render_node_raster_bytes`](crate::render_node_raster_bytes) returns.
    pub fn encode(&self) -> Result<Vec<u8>, ExportError> {
        encode_image(&self.image, self.format)
    }
}

/// Paint one node of the active page, without encoding it. Fails like
/// [`export_node_raster`](crate::export_node_raster) does before it encodes.
pub fn paint_node_pixels(
    scene: &LayoutScene,
    node_id: &str,
    format: RasterFormat,
    scale: f32,
) -> Result<RasterPixels, ExportError> {
    let page = scene.active_page().ok_or(ExportError::NoActivePage)?;
    let node = page
        .find(node_id)
        .ok_or_else(|| ExportError::NodeNotFoundOnActivePage {
            node_id: node_id.to_string(),
        })?;
    let bounds = node_painted_bounds(node)?;
    let mut surface = paint_raster_surface(bounds, format, clamp_scale(scale), MARGIN, |canvas| {
        page.image_thumbs.scope(|| paint_node(canvas, node));
    })?;
    Ok(RasterPixels {
        // Taken once painting is done and the surface goes away, so the
        // snapshot never has to split off a copy.
        image: surface.image_snapshot(),
        format,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_snapshot_keeps_the_surface_buffer() {
        let info = crate::raster_info(40, 30);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
        surface.canvas().clear(skia_safe::Color::RED);
        let painted = surface.peek_pixels().expect("pixels").addr();
        let image = surface.image_snapshot();
        drop(surface);
        assert_eq!(image.peek_pixels().expect("pixels").addr(), painted);
    }
}
