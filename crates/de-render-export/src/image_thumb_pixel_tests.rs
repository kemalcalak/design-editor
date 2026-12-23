//! #486: an image whose raster is not ready shows its blur-up thumbnail, on
//! the canvas painter and in an export.

use super::test_support::{filled_rect, scene_with};
use super::*;
use de_editor_ui::layout_scene::{MaskType, NodeKind, SceneFillLayer, SceneImageFit};
use de_editor_ui::widgets::{canvas_viewport_paint, PaintCx};
use de_editor_ui::{Color, ImageBlendMode, Point2D};
use de_host_native::{NativeBackend, NativeFrameBackend};
use jian_ops_schema::image_thumbs::{with_thread_table, ImageThumbs};
use std::sync::Arc;

/// Never fetched here, so the full raster stays unavailable.
const SRC: &str = "https://example.invalid/486.png";
const GREY: Color = Color {
    r: 0.85,
    g: 0.86,
    b: 0.88,
    a: 1.0,
};

fn red_thumbs(id: u64) -> ImageThumbs {
    let mut surface = skia_safe::surfaces::raster_n32_premul((8, 8)).expect("surface");
    surface.canvas().clear(skia_safe::Color::RED);
    let jpeg = surface
        .image_snapshot()
        .encode(None, skia_safe::EncodedImageFormat::JPEG, 90)
        .expect("jpeg")
        .as_bytes()
        .to_vec();
    let thumbs = ImageThumbs::new();
    thumbs.store(id, jpeg);
    thumbs
}

/// A 100×50 image node, shaped as the loader builds one.
fn image_node(id: u64) -> SceneNode {
    let mut node = filled_rect("image", 0.0, 0.0, 100.0, 50.0, GREY);
    node.image_src = Some(Arc::from(SRC));
    node.image_src_id = id;
    node
}

/// The same area painted through an image fill layer instead.
fn image_fill(id: u64) -> SceneNode {
    let mut node = filled_rect("fill", 0.0, 0.0, 100.0, 50.0, GREY);
    node.fill = None;
    node.fill_layers = vec![SceneFillLayer::Image {
        src: Arc::from(SRC),
        src_id: id,
        fit: Default::default(),
        transform: None,
        original_size: None,
        tile_scale: 1.0,
        adjustments: Default::default(),
        opacity: 1.0,
        blend_mode: ImageBlendMode::Normal,
    }];
    node
}

fn rgba(image: &skia_safe::Image, x: i32, y: i32) -> [u8; 4] {
    let info = skia_safe::ImageInfo::new(
        (1, 1),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut pixel = [0u8; 4];
    assert!(image.read_pixels(
        &info,
        pixel.as_mut_slice(),
        4,
        (x, y),
        skia_safe::image::CachingHint::Allow,
    ));
    pixel
}

fn is_red([r, g, b, a]: [u8; 4]) -> bool {
    r > 200 && g < 60 && b < 60 && a == 255
}

/// Paint through the canvas painter, with no decode pump.
fn canvas(node: &SceneNode, thumbs: &ImageThumbs) -> skia_safe::Image {
    let mut surface = skia_safe::surfaces::raster_n32_premul((100, 50)).expect("surface");
    let mut backend = NativeBackend::with_dpi(1.0);
    {
        let mut frame = NativeFrameBackend::new(&mut backend, surface.canvas());
        let mut cx = PaintCx {
            backend: &mut frame,
        };
        with_thread_table(thumbs, || {
            canvas_viewport_paint::paint_node(
                &mut cx,
                node,
                Point2D::ZERO,
                1.0,
                Rect::xywh(0.0, 0.0, 100.0, 50.0),
            );
        });
    }
    surface.image_snapshot()
}

#[test]
fn canvas_shows_the_thumbnail_of_an_image_node_and_an_image_fill() {
    let id = 0x4860_1001;
    let thumbs = red_thumbs(id);
    for node in [image_node(id), image_fill(id)] {
        let image = canvas(&node, &thumbs);
        // Cover: the thumbnail reaches the corners, and no dashed border or
        // glyph lands on it.
        for (x, y) in [(0, 0), (50, 25), (99, 49)] {
            assert!(is_red(rgba(&image, x, y)), "{} at {x},{y}", node.id);
        }
    }
}

#[test]
fn canvas_mask_source_with_a_thumbnail_reveals_nothing() {
    let id = 0x4860_1002;
    let thumbs = red_thumbs(id);
    let mut mask = image_node(id);
    mask.mask_type = Some(MaskType::Alpha);
    let mut board = SceneNode::leaf("board", NodeKind::Frame);
    board.bounds = Rect::xywh(0.0, 0.0, 100.0, 50.0);
    board.children = vec![
        filled_rect("content", 0.0, 0.0, 100.0, 50.0, Color::BLACK),
        mask,
    ];

    let image = canvas(&board, &thumbs);

    assert_eq!(rgba(&image, 50, 25)[3], 0);
}

#[test]
fn png_export_shows_the_thumbnail_letterboxed_like_the_image() {
    let id = 0x4860_1003;
    let mut node = image_node(id);
    node.image_fit = SceneImageFit::Fit;
    let mut scene = scene_with(vec![node]);
    scene.pages[0].image_thumbs = red_thumbs(id).into();

    let png = render_node_raster_bytes(&scene, "image", RasterFormat::Png, 1.0).expect("export");
    let image = skia_safe::Image::from_encoded(skia_safe::Data::new_copy(&png)).expect("png");

    assert!(is_red(rgba(&image, 50, 25)));
    assert!(is_red(rgba(&image, 27, 2)));
    assert_eq!(rgba(&image, 5, 25)[3], 0, "outside the contained rect");
}
