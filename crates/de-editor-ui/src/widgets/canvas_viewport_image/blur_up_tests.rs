use super::test_support::lock_statics;
use super::*;
use crate::layout_scene::{NodeKind, SceneImageFit};
use crate::{Color, ImageBlendMode, Point2D, RenderBackend, TextLayout};

#[derive(Debug, PartialEq)]
enum Op {
    Fill(Rect),
    Thumb(Rect),
    Glyph,
    Layer(f32),
}

#[derive(Default)]
struct BlurCaptureBackend {
    ops: Vec<Op>,
}

impl RenderBackend for BlurCaptureBackend {
    fn begin_frame(&mut self) {}
    fn end_frame(&mut self) {}
    fn fill_rect(&mut self, rect: Rect, _: Color) {
        self.ops.push(Op::Fill(rect));
    }
    fn stroke_rect(&mut self, _: Rect, _: Color, _: f32) {}
    fn draw_text(&mut self, _: &TextLayout, _: Point2D) {}
    fn clip_rect(&mut self, _: Rect) {}
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: Point2D) {}
    fn stroke_line(&mut self, _: Point2D, _: Point2D, _: Color, _: f32) {
        self.ops.push(Op::Glyph);
    }
    fn fill_round_rect(&mut self, rect: Rect, _: f32, _: Color) {
        self.ops.push(Op::Fill(rect));
    }
    fn stroke_round_rect(&mut self, _: Rect, _: f32, _: Color, _: f32) {}
    fn stroke_svg_path(&mut self, _: &str, _: Point2D, _: f32, _: Color, _: f32) {}
    fn push_composite_layer(&mut self, _: Rect, opacity: f32, _: ImageBlendMode) {
        self.ops.push(Op::Layer(opacity));
    }
    fn image_decoded(&mut self, _: u64, _: &[u8], _: u32) -> bool {
        false
    }
    fn image_resident(&mut self, _: u64) -> bool {
        false
    }
    fn draw_image_thumb(&mut self, rect: Rect, _: u64, _: &[u8]) {
        self.ops.push(Op::Thumb(rect));
    }
    fn resize(&mut self, _: u32, _: u32) {}
    fn dpi_scale(&self) -> f32 {
        1.0
    }
}

const SRC: &str = "data:image/png;base64,QUJD";
const NODE: Rect = Rect {
    origin: Point2D { x: 0.0, y: 0.0 },
    size: Point2D { x: 100.0, y: 50.0 },
};

/// Just enough of a PNG for the header size reader.
fn header(width: u32, height: u32) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&width.to_be_bytes());
    png.extend_from_slice(&height.to_be_bytes());
    png
}

/// An image node under `id` with a grey fill and, optionally, a thumbnail.
fn image_node(id: u64, thumb: Option<Vec<u8>>) -> SceneNode {
    if let Some(thumb) = thumb {
        jian_ops_schema::image_thumbs::store_thumb(id, thumb);
    }
    let mut node = SceneNode::leaf("image", NodeKind::Rect);
    node.image_src_id = id;
    node.fill = Some(Color::WHITE);
    node
}

fn paint(node: &SceneNode, fill_layer: bool) -> Vec<Op> {
    let mut backend = BlurCaptureBackend::default();
    let mut cx = PaintCx {
        backend: &mut backend,
    };
    if fill_layer {
        paint_image_fill(&mut cx, node, NODE, 1.0, SRC);
    } else {
        paint_image_node(&mut cx, node, NODE, 1.0, SRC);
    }
    backend.ops
}

#[test]
fn thumbnail_paints_over_the_fill_without_placeholder_art() {
    let _guard = lock_statics();
    let node = image_node(0x4860_0001, Some(header(32, 16)));

    assert_eq!(paint(&node, false), [Op::Fill(NODE), Op::Thumb(NODE)]);
}

#[test]
fn missing_or_unusable_thumbnail_paints_the_placeholder() {
    let _guard = lock_statics();
    let cases = [
        (0x4860_0002, None),
        (0x4860_0003, Some(b"no readable size".to_vec())),
        (0x4860_0004, Some(header(64, 64))),
    ];
    for (id, thumb) in cases {
        let ops = paint(&image_node(id, thumb), false);
        assert_eq!(ops[0], Op::Fill(NODE), "{ops:?}");
        assert!(ops.contains(&Op::Glyph), "{ops:?}");
        assert!(!ops.iter().any(|op| matches!(op, Op::Thumb(_))), "{ops:?}");
    }
}

#[test]
fn image_fill_shows_its_thumbnail_and_is_otherwise_transparent() {
    let _guard = lock_statics();
    let mut with_thumb = image_node(0x4860_0005, Some(header(32, 16)));
    with_thumb.fill = None;
    with_thumb.opacity = 0.5;
    let mut without = image_node(0x4860_0006, None);
    without.fill = None;

    assert_eq!(paint(&with_thumb, true), [Op::Layer(0.5), Op::Thumb(NODE)]);
    assert_eq!(paint(&without, true), []);
}

#[test]
fn mask_source_draws_nothing_even_with_a_thumbnail() {
    let _guard = lock_statics();
    let node = image_node(0x4860_0007, Some(header(32, 16)));

    assert_eq!(as_mask_source(|| paint(&node, false)), []);
    assert_eq!(as_mask_source(|| paint(&node, true)), []);
    assert!(!paint(&node, false).is_empty(), "the flag is restored");
}

#[test]
fn fit_mode_letterboxes_the_thumbnail_unless_a_transform_overrides_it() {
    let _guard = lock_statics();
    let mut node = image_node(0x4860_0008, Some(header(16, 16)));
    node.image_fit = SceneImageFit::Fit;
    let contained = Rect::xywh(25.0, 0.0, 50.0, 50.0);
    assert_eq!(
        paint(&node, false),
        [Op::Fill(contained), Op::Thumb(contained)]
    );

    node.image_transform = Some([1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    assert_eq!(paint(&node, false), [Op::Fill(NODE), Op::Thumb(NODE)]);
}
