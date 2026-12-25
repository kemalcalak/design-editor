//! Canvas edits that would pass the nesting limit (#511): each says so in a
//! toast and leaves the document, the selection and the undo stack alone.

use super::WidgetHostNative;
use de_editor_core::nesting_depth::{DOCUMENT_STACK_BYTES, MAX_NODE_DEPTH};
use de_editor_core::{EditorState, NodeId, PenNodeExt};
use jian_ops_schema::node::PenNode;

const VIEWPORT_W: f32 = 1440.0;
const VIEWPORT_H: f32 = 900.0;

fn node(json: serde_json::Value) -> PenNode {
    serde_json::from_value(json).expect("test node")
}

/// `target`: frames `t1` … over each other, one level short of the limit.
/// `pair` and `other` hold a child each, so neither fits in the last one.
fn host() -> WidgetHostNative {
    let mut target: Option<PenNode> = None;
    for level in (1..MAX_NODE_DEPTH).rev() {
        let (x, y) = if level == 1 { (700, 60) } else { (0, 0) };
        let mut frame = node(serde_json::json!({
            "type": "frame", "id": format!("t{level}"),
            "x": x, "y": y, "width": 220, "height": 160
        }));
        *frame.children_mut_or_insert().expect("container") = target.into_iter().collect();
        target = Some(frame);
    }
    let pair = |id: &str, y: i32| {
        node(serde_json::json!({
            "type": "frame", "id": id, "x": 10, "y": y, "width": 50, "height": 50,
            "children": [{"type": "rectangle", "id": format!("{id}-in"),
                          "width": 50, "height": 50}]
        }))
    };
    let mut source = node(serde_json::json!({
        "type": "frame", "id": "src", "x": 400, "y": 60, "width": 200, "height": 160
    }));
    *source.children_mut_or_insert().expect("container") =
        vec![pair("pair", 10), pair("other", 80)];
    let mut doc = EditorState::new().doc;
    doc.children = vec![source, target.expect("frames")];
    let mut host = WidgetHostNative::new();
    *host.editor_state_mut() = EditorState::from_document(doc);
    host.editor_state_mut().editor_ui.entered_container = Some(NodeId::new("src"));
    host.mark_paint_dirty_for_test();
    host
}

fn on_document_stack(test: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(DOCUMENT_STACK_BYTES)
        .spawn(test)
        .expect("spawn")
        .join()
        .expect("fits the document stack");
}

fn screen_at(host: &WidgetHostNative, x: f32, y: f32) -> (f32, f32) {
    let (left, top, _, _) = host.canvas_region(VIEWPORT_W, VIEWPORT_H);
    (left + x, top + y)
}

fn press(host: &mut WidgetHostNative, x: f32, y: f32) {
    let (x, y) = screen_at(host, x, y);
    host.apply_press(x, y, VIEWPORT_W, VIEWPORT_H);
}

fn move_to(host: &mut WidgetHostNative, x: f32, y: f32) {
    let (x, y) = screen_at(host, x, y);
    host.apply_cursor_move(x, y);
}

fn drop_at(host: &mut WidgetHostNative, x: f32, y: f32) {
    move_to(host, x - 30.0, y);
    move_to(host, x, y);
    let _ = host.apply_release_with_viewport(VIEWPORT_W, VIEWPORT_H);
}

fn toast_key(host: &WidgetHostNative) -> Option<&str> {
    let toast = host.editor_state().editor_ui.editor_toast.as_ref()?;
    Some(&toast.i18n_key)
}

/// `edit` is refused, says so, and is no undo step.
fn assert_refused(host: &mut WidgetHostNative, edit: impl FnOnce(&mut WidgetHostNative)) {
    let before = host.editor_state().doc.clone();
    let revision = host.editor_state().document_revision();
    let undo = host.editor_state().history.past.len();
    edit(host);
    assert_eq!(toast_key(host), Some("nesting.refused"));
    let state = host.editor_state();
    assert_eq!(state.doc, before);
    assert_eq!(state.document_revision(), revision, "nothing to save");
    assert_eq!(state.history.past.len(), undo);
    host.editor_state_mut().editor_ui.dismiss_toast();
}

fn scene_x(host: &mut WidgetHostNative, id: &str) -> f32 {
    let scene = host.layout_scene();
    let page = scene.active_page().expect("page");
    page.find(id).expect("scene node").bounds.origin.x
}

#[test]
fn a_refused_drop_leaves_the_node_where_it_came_from() {
    on_document_stack(|| {
        let mut host = host();
        let at = scene_x(&mut host, "pair");
        assert_refused(&mut host, |host| {
            press(host, 435.0, 95.0);
            assert_eq!(host.editor_state().selection.anchor, NodeId::new("pair"));
            drop_at(host, 800.0, 130.0);
        });
        assert_eq!(host.editor_state().selection.anchor, NodeId::new("pair"));
        assert_eq!(scene_x(&mut host, "pair"), at, "drawn back in its place");
        // The next drag, one that fits, goes as in a host that refused none.
        let mut fresh = super::nesting_refusal_tests::host();
        for host in [&mut host, &mut fresh] {
            host.set_now_ms(5_000);
            press(host, 435.0, 95.0);
            drop_at(host, 700.0, 500.0);
            assert_eq!(toast_key(host), None);
            assert_eq!(host.editor_state().doc.children.len(), 3);
        }
        assert_eq!(host.editor_state().doc, fresh.editor_state().doc);
    });
}

#[test]
fn a_refused_drop_takes_the_whole_gesture_back() {
    on_document_stack(|| {
        // The copies of an option drag go too.
        let mut copying = host();
        assert_refused(&mut copying, |host| {
            press(host, 435.0, 95.0);
            host.set_modifier_alt(true);
            drop_at(host, 800.0, 130.0);
            host.set_modifier_alt(false);
        });
        // And every node of a multi-selection, fitting or not.
        let mut several = host();
        several
            .editor_state_mut()
            .set_single_selection(NodeId::new("pair"));
        several
            .editor_state_mut()
            .toggle_selection(NodeId::new("other"));
        assert_refused(&mut several, |host| {
            press(host, 435.0, 95.0);
            assert_eq!(host.editor_state().selection_count(), 2);
            drop_at(host, 800.0, 110.0);
        });
        assert_eq!(several.editor_state().selection_count(), 2);
    });
}

/// An agent writes while the user holds the mouse button: its write was
/// reported as done, so a refused drop must not take it along.
#[test]
fn a_refused_drop_keeps_what_was_written_during_the_drag() {
    type Write = fn(&mut EditorState);
    let command: Write = |state| {
        assert!(state.apply(de_editor_core::EditorCommand::PatchNodeData {
            node_id: NodeId::new("other"),
            patch_json: r#"{"name":"agent"}"#.into(),
            page_id: None,
        }));
    };
    let direct: Write = |state| {
        let other = de_editor_core::walkers::find_node_mut(
            state.active_children_mut(),
            &NodeId::new("other"),
        );
        other.expect("other").base_mut().name = Some("agent".into());
        state.mark_document_changed();
    };
    for write in [command, direct] {
        for copying in [false, true] {
            on_document_stack(move || {
                let mut host = host();
                let mut expected = host.editor_state().doc.clone();
                expected.children[0].children_mut().expect("source")[1]
                    .base_mut()
                    .name = Some("agent".into());
                let at = scene_x(&mut host, "pair");
                press(&mut host, 435.0, 95.0);
                host.set_modifier_alt(copying);
                move_to(&mut host, 600.0, 130.0);
                write(host.editor_state_mut());
                drop_at(&mut host, 800.0, 130.0);
                host.set_modifier_alt(false);
                assert_eq!(toast_key(&host), Some("nesting.refused"));
                assert_eq!(host.editor_state().doc, expected);
                assert_eq!(host.editor_state().selection.anchor, NodeId::new("pair"));
                assert_eq!(scene_x(&mut host, "pair"), at, "drawn back in its place");
            });
        }
    }
}

#[test]
fn a_refused_drop_leaves_redo_alone() {
    on_document_stack(|| {
        let mut host = host();
        host.editor_state_mut().commit_history();
        assert!(host.editor_state_mut().undo());
        assert_refused(&mut host, |host| {
            press(host, 435.0, 95.0);
            drop_at(host, 800.0, 130.0);
        });
        assert!(host.editor_state().history.can_redo());
    });
}

#[test]
fn a_refused_paste_and_group_say_so() {
    on_document_stack(|| {
        let mut host = host();
        host.editor_state_mut()
            .set_single_selection(NodeId::new("pair"));
        assert!(host.apply_copy());
        let deepest = NodeId::new(format!("t{}", MAX_NODE_DEPTH - 1));
        host.editor_state_mut().set_single_selection(deepest);
        assert_refused(&mut host, |host| assert!(host.apply_paste()));

        // One more level at the bottom, and a group has no room above it.
        let leaf = node(serde_json::json!({"type": "rectangle", "id": "leaf"}));
        let deepest = NodeId::new(format!("t{}", MAX_NODE_DEPTH - 1));
        de_editor_core::walkers::find_node_mut(
            host.editor_state_mut().active_children_mut(),
            &deepest,
        )
        .and_then(PenNodeExt::children_mut)
        .expect("deepest")
        .push(leaf);
        host.editor_state_mut()
            .set_single_selection(NodeId::new("t1"));
        assert_refused(&mut host, |host| assert!(host.apply_group()));
        assert_refused(&mut host, |host| {
            let too_deep = host.editor_state().doc.children[1].clone();
            let mut wrap = node(serde_json::json!({"type": "frame", "id": "w"}));
            wrap.children_mut_or_insert().expect("frame").push(too_deep);
            assert!(host.paste_figma_nodes(vec![wrap], VIEWPORT_W, VIEWPORT_H));
        });
    });
}

#[test]
fn a_refused_layer_drop_says_so() {
    on_document_stack(|| {
        let mut host = host();
        let deepest = NodeId::new(format!("t{}", MAX_NODE_DEPTH - 1));
        assert_refused(&mut host, |host| {
            host.drop_layer(
                NodeId::new("pair"),
                de_editor_ui::widgets::DropPosition::Into,
                deepest,
            );
        });
    });
}
