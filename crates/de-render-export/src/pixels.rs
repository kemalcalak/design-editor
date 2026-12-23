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

/// Pixels of one painted node: plain bytes, so they can change threads.
pub struct RasterPixels {
    width: i32,
    height: i32,
    row_bytes: usize,
    bytes: Vec<u8>,
    format: RasterFormat,
}

impl RasterPixels {
    /// Memory the pixels hold.
    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    /// The encoded file, byte for byte what
    /// [`render_node_raster_bytes`](crate::render_node_raster_bytes) returns.
    pub fn encode(&self) -> Result<Vec<u8>, ExportError> {
        let image = skia_safe::images::raster_from_data(
            &crate::raster_info(self.width, self.height),
            skia_safe::Data::new_copy(&self.bytes),
            self.row_bytes,
        )
        .ok_or(ExportError::SurfaceAlloc)?;
        encode_image(&image, self.format)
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
    let pixmap = surface.peek_pixels().ok_or(ExportError::SurfaceAlloc)?;
    Ok(RasterPixels {
        width: pixmap.width(),
        height: pixmap.height(),
        row_bytes: pixmap.row_bytes(),
        bytes: pixmap.bytes().ok_or(ExportError::SurfaceAlloc)?.to_vec(),
        format,
    })
}
