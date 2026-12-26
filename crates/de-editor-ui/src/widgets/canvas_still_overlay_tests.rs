//! "Animations and effects" off (#402): the agent's work is there at once and
//! nothing over it moves.

use crate::layout_scene::{LayoutScene, NodeKind, SceneNode, ScenePage};
use crate::widgets::canvas_agent_cursor::{paint_agent_cursors, AgentCursorLook};
use crate::widgets::canvas_generation_visibility::{generation_deadline_ms, OFFSCREEN_TICK_MS};
use crate::widgets::test_capture_backend::CaptureBackend;
use crate::widgets::{canvas_placeholder, canvas_shader_clock, CanvasViewport, PaintCx, Widget};
use crate::{Color, Point2D, Rect};
use de_editor_core::agent_indicators as ind;
use de_editor_core::EditorState;

const CANVAS: Rect = Rect::xywh(0.0, 0.0, 800.0, 600.0);

/// A frame holding two filled boxes and an empty section.
fn scene() -> LayoutScene {
    let mut page = SceneNode::leaf("page", NodeKind::Frame);
    page.bounds = Rect::xywh(40.0, 40.0, 400.0, 400.0);
    let child = |id: &str, kind, y: f32, fill| {
        let mut node = SceneNode::leaf(id, kind);
        node.bounds = Rect::xywh(50.0, y, 80.0, 40.0);
        node.fill = fill;
        node
    };
    page.children = vec![
        child("first", NodeKind::Rect, 50.0, Some(Color::RED)),
        child("second", NodeKind::Rect, 140.0, Some(Color::RED)),
        child("shell", NodeKind::Frame, 240.0, None),
    ];
    LayoutScene {
        pages: vec![ScenePage {
            id: "p".into(),
            name: "p".into(),
            children: vec![page],
            image_thumbs: Default::default(),
        }],
        active_page_index: 0,
    }
}

/// What one frame of the canvas paints at `now_ms`.
fn frame(state: &EditorState, now_ms: u64) -> CaptureBackend {
    let scene = scene();
    let mut canvas = CanvasViewport::from_editor(state, &scene);
    canvas.now_ms = now_ms;
    let mut backend = CaptureBackend::default();
    canvas.paint(
        &mut PaintCx {
            backend: &mut backend,
        },
        CANVAS,
    );
    backend
}

fn state(animations: bool) -> EditorState {
    let mut state = EditorState::default();
    state.editor_ui.prefs.animations = animations;
    state
}

fn filled(backend: &CaptureBackend) -> usize {
    let fills = backend.rect_fills.iter().filter(|(_, c)| *c == Color::RED);
    fills.count()
}

#[test]
fn a_batch_is_there_at_once_and_the_run_only_ticks() {
    let _guard = crate::agent_indicator_test_support::lock();
    for animations in [true, false] {
        ind::clear();
        let epoch = ind::begin();
        ind::add_frame(epoch, "page", "#FF6B6B", "Agent");
        ind::confirm_cursor_agent(epoch, "#FF6B6B", "Agent");
        ind::add_reveal(epoch, "first", 10_400);
        ind::add_reveal(epoch, "second", 12_000);
        let state = state(animations);
        let shown = frame(&state, 10_000);
        assert_eq!(filled(&shown), if animations { 0 } else { 2 });
        let next = generation_deadline_ms(10_000).expect("the run goes on");
        if animations {
            assert!(next < 10_000 + OFFSCREEN_TICK_MS);
        } else {
            assert_eq!(next, 10_000 + OFFSCREEN_TICK_MS);
            // Any later frame is the same picture: no sweep, sway or breath.
            let later = frame(&state, 10_731);
            assert_eq!(shown.rect_fills, later.rect_fills);
            assert_eq!(shown.round_fills, later.round_fills);
            // A finished run leaves with its next frame.
            ind::finish_if_epoch(epoch);
            frame(&state, 10_900);
            assert!(!ind::is_active());
        }
    }
    ind::clear();
}

/// The cursor stands on the newest element, wherever it was before.
#[test]
fn the_cursor_stands_on_the_newest_element() {
    let _guard = crate::agent_indicator_test_support::lock();
    ind::clear();
    let epoch = ind::begin();
    ind::confirm_cursor_agent(epoch, "#FF6B6B", "Agent");
    let node = |id: &str, x: f32| {
        let mut node = SceneNode::leaf(id, NodeKind::Rect);
        node.bounds = Rect::xywh(x, 100.0, 40.0, 40.0);
        node
    };
    let roots = [node("first", 100.0), node("second", 400.0)];
    ind::add_reveal(epoch, "first", 10_400);
    ind::add_reveal(epoch, "second", 12_000);
    let paint = |now_ms: u64| {
        ind::settle_reveals(now_ms);
        let indicators = ind::snapshot_at_if_active(now_ms).expect("live");
        let mut backend = CaptureBackend::default();
        let mut cx = PaintCx {
            backend: &mut backend,
        };
        let look = AgentCursorLook {
            still: true,
            ..Default::default()
        };
        let origin = Point2D::ZERO;
        paint_agent_cursors(
            &mut cx,
            &roots,
            origin,
            1.0,
            now_ms,
            &indicators,
            look,
            CANVAS,
        );
        backend.texts.first().expect("the name").1
    };
    let at = paint(10_000);
    assert!(at.x > 380.0, "{at:?}");
    for now_ms in [10_100, 10_700, 11_333, 15_000] {
        assert_eq!(paint(now_ms), at, "{now_ms}");
    }
    ind::clear();
}

/// An in-progress frame keeps its panel, without the sweep.
#[test]
fn a_placeholder_frame_asks_for_no_frames() {
    let mut node = SceneNode::leaf("busy", NodeKind::Frame);
    node.bounds = Rect::xywh(0.0, 0.0, 200.0, 120.0);
    node.placeholder = true;
    let paint = |now_ms: u64| {
        canvas_shader_clock::begin_frame(now_ms);
        let mut backend = CaptureBackend::default();
        let mut cx = PaintCx {
            backend: &mut backend,
        };
        let painted = canvas_placeholder::with_overlay(true, || {
            canvas_placeholder::paint(&mut cx, &node, node.bounds, 1.0, now_ms)
        });
        assert!(painted);
        assert_eq!(canvas_shader_clock::next_deadline_ms(now_ms), None);
        backend.rect_fills
    };
    let first = paint(1_000);
    assert!(!first.is_empty());
    assert_eq!(first, paint(1_700));
}
