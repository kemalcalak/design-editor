//! Dropping component instances into an instance's slot frame (#376): the
//! press, move, release path of the native host.

use super::WidgetHostNative;
use de_editor_core::{NodeId, PenNodeExt};
use jian_ops_schema::node::PenNode;
use serde_json::{json, Value};

const VIEWPORT_W: f32 = 1440.0;
const VIEWPORT_H: f32 = 900.0;

/// `c1` shows a card at (400, 260, 240×200) whose `actions` slot frame
/// covers its top half. `b1` / `b2` are button instances beside it, `c2`
/// another card, `box` a plain shape. The masters are out of the way.
fn doc(layout: &str) -> String {
    json!({"version":"1.0.0","children":[
        {"type":"ref","id":"c1","ref":"card","x":400,"y":260},
        {"type":"ref","id":"b1","ref":"btn","x":700,"y":260},
        {"type":"ref","id":"b2","ref":"btn","x":700,"y":320},
        {"type":"ref","id":"c2","ref":"card","x":700,"y":500},
        {"type":"rectangle","id":"box","x":820,"y":260,"width":40,"height":40,
         "fill":[{"type":"solid","color":"#111827"}]},
        {"type":"frame","id":"btn","name":"Button","reusable":true,"x":0,"y":2000,
         "width":60,"height":30,"fill":[{"type":"solid","color":"#2563EB"}]},
        {"type":"frame","id":"card","name":"Card","reusable":true,"x":400,"y":2000,
         "width":240,"height":200,"fill":[{"type":"solid","color":"#FFFFFF"}],
         "componentProperties":{"actions":{"type":"slot",
            "bind":[{"node":"hole","field":"children"}]}},
         "children":[{"type":"frame","id":"hole","x":0,"y":0,"width":240,"height":100,
            "layout":layout,"slot":["btn"],
            "children":[{"type":"ref","id":"ok","ref":"btn"}]}]}
    ]})
    .to_string()
}

fn host(layout: &str) -> WidgetHostNative {
    let mut host = WidgetHostNative::new();
    let doc = jian_ops_schema::load_str(&doc(layout)).unwrap().value;
    *host.editor_state_mut() = de_editor_core::EditorState::from_document(doc);
    host.mark_paint_dirty_for_test();
    host
}

fn screen(host: &WidgetHostNative, x: f32, y: f32) -> (f32, f32) {
    let (left, top, _, _) = host.canvas_region(VIEWPORT_W, VIEWPORT_H);
    (left + x, top + y)
}

/// Press `id` at `from`, move to `to`; the drag is still held.
fn drag(host: &mut WidgetHostNative, id: &str, from: (f32, f32), to: (f32, f32)) {
    let (x, y) = screen(host, from.0, from.1);
    host.apply_press(x, y, VIEWPORT_W, VIEWPORT_H);
    assert_eq!(host.editor_state().selection.anchor, NodeId::new(id));
    let (x, y) = screen(host, to.0, to.1);
    host.apply_cursor_move(x, y);
}

fn release(host: &mut WidgetHostNative) {
    let _ = host.apply_release_with_viewport(VIEWPORT_W, VIEWPORT_H);
}

fn content(host: &WidgetHostNative) -> Vec<Value> {
    let children = host.editor_state().active_children();
    match de_editor_core::walkers::find_node(children, &NodeId::new("c1")) {
        Some(PenNode::Ref(card)) => json!(card.descendants)["hole"]["children"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
        other => panic!("{other:?}"),
    }
}

fn ids(host: &WidgetHostNative) -> Vec<String> {
    let id = |node: &Value| node["id"].as_str().unwrap().to_string();
    content(host).iter().map(id).collect()
}

fn on_page(host: &WidgetHostNative, id: &str) -> bool {
    let children = host.editor_state().active_children();
    children.iter().any(|node| node.id_str() == id)
}

#[test]
fn a_dropped_instance_fills_the_slot_in_one_undo_step() {
    let mut host = host("horizontal");
    drag(&mut host, "b1", (730.0, 275.0), (500.0, 310.0));
    let indicator = &host.editor_state().editor_ui.canvas_drop_indicator;
    let target = indicator.as_ref().and_then(|shown| shown.target);
    let target = target.expect("the slot frame is highlighted");
    assert_eq!((target.w, target.h), (240.0, 100.0));
    assert!(
        content(&host).is_empty(),
        "nothing is written before release"
    );
    release(&mut host);

    assert_eq!(ids(&host), ["b1"]);
    assert!(!on_page(&host, "b1"));
    assert!(content(&host)[0].get("x").is_none(), "it joins the row");
    assert_eq!(
        host.editor_state().selection.anchor,
        NodeId::new("c1__b1"),
        "it stays selected"
    );

    // The next one lands by position: left of the first.
    drag(&mut host, "b2", (730.0, 335.0), (402.0, 310.0));
    release(&mut host);
    assert_eq!(ids(&host), ["b2", "b1"]);
    assert!(host.editor_state().duplicate_ids().is_empty());

    host.editor_state_mut().undo();
    assert_eq!(ids(&host), ["b1"]);
    host.editor_state_mut().undo();
    assert!(content(&host).is_empty());
    assert!(on_page(&host, "b1") && on_page(&host, "b2"));
}

#[test]
fn a_free_form_slot_keeps_the_drop_position() {
    let mut host = host("none");
    drag(&mut host, "b1", (730.0, 275.0), (500.0, 310.0));
    release(&mut host);
    let dropped = &content(&host)[0];
    assert!(
        (dropped["x"].as_f64().unwrap() - 70.0).abs() < 1.0,
        "{dropped}"
    );
    assert!(
        (dropped["y"].as_f64().unwrap() - 35.0).abs() < 1.0,
        "{dropped}"
    );
}

#[test]
fn a_component_in_itself_and_plain_shapes_stay_on_the_page() {
    let mut host = host("horizontal");
    for (id, from) in [("c2", (820.0, 650.0)), ("box", (840.0, 280.0))] {
        // Its centre ends inside the slot frame.
        let grab = if id == "c2" {
            (500.0, 360.0)
        } else {
            (500.0, 310.0)
        };
        drag(&mut host, id, from, grab);
        assert!(host
            .editor_state()
            .editor_ui
            .canvas_drop_indicator
            .is_none());
        release(&mut host);
        assert!(content(&host).is_empty(), "{id}");
        assert!(on_page(&host, id));
    }
}

#[test]
fn a_multi_selection_drops_together() {
    let mut host = host("vertical");
    let state = host.editor_state_mut();
    state.set_single_selection(NodeId::new("b2"));
    state.toggle_selection(NodeId::new("b1"));
    drag(&mut host, "b1", (730.0, 275.0), (500.0, 280.0));
    release(&mut host);
    assert_eq!(ids(&host).len(), 2, "{:?}", ids(&host));
    assert!(!on_page(&host, "b1") && !on_page(&host, "b2"));
    assert_eq!(host.editor_state().selection_count(), 2);
    host.editor_state_mut().undo();
    assert!(content(&host).is_empty());
}

/// Press `b1` and move in small steps; the drop index builds of all moves.
fn builds_over_moves(host: &mut WidgetHostNative, step: f32) -> usize {
    let before = host.canvas_drop.builds();
    drag(host, "b1", (730.0, 275.0), (736.0, 281.0));
    for n in 1..=10 {
        let (x, y) = screen(host, 736.0 + n as f32 * step, 281.0);
        host.apply_cursor_move(x, y);
    }
    host.canvas_drop.builds() - before
}

#[test]
fn a_drag_builds_its_drop_index_once() {
    let mut single = host("horizontal");
    // Across the card's slot and back out of it.
    assert_eq!(builds_over_moves(&mut single, -23.0), 1);
    let shown = &single.editor_state().editor_ui.canvas_drop_indicator;
    assert!(shown.is_some(), "the kept index still finds the slot");

    let mut several = host("horizontal");
    several
        .editor_state_mut()
        .set_single_selection(NodeId::new("b2"));
    several
        .editor_state_mut()
        .toggle_selection(NodeId::new("b1"));
    assert_eq!(builds_over_moves(&mut several, -23.0), 1);
    assert_eq!(several.editor_state().selection_count(), 2);
}

/// The button nests 127 levels: whole on the page, too deep two further down.
#[test]
fn a_drop_that_would_nest_too_deep_is_taken_back() {
    use de_editor_core::nesting_depth::{DOCUMENT_STACK_BYTES, MAX_NODE_DEPTH};
    let test = || {
        let mut host = host("horizontal");
        let mut doc = host.editor_state().doc.clone();
        let frame = |id: String| -> PenNode {
            serde_json::from_value(json!({"type":"frame","id":id,"width":9,"height":9})).unwrap()
        };
        let mut inner = frame("deep".into());
        for level in 3..MAX_NODE_DEPTH {
            let mut outer = frame(format!("deep{level}"));
            *outer.children_mut_or_insert().unwrap() = vec![inner];
            inner = outer;
        }
        // A button of its own: the card's default content shows the other.
        let mut master = doc.children[5].clone();
        master.base_mut().id = "tall".into();
        *master.children_mut_or_insert().unwrap() = vec![inner];
        doc.children.push(master);
        if let PenNode::Ref(button) = &mut doc.children[1] {
            button.target = "tall".into();
        }
        *host.editor_state_mut() = de_editor_core::EditorState::from_document(doc.clone());
        host.mark_paint_dirty_for_test();
        let undo = host.editor_state().history.past.len();

        // Twice: the first refusal leaves nothing behind for the next drag.
        for _ in 0..2 {
            drag(&mut host, "b1", (730.0, 275.0), (500.0, 310.0));
            release(&mut host);
            let state = host.editor_state();
            let toast = state.editor_ui.editor_toast.as_ref().expect("a message");
            assert_eq!(toast.i18n_key, "nesting.instancesRefused");
            assert_eq!(state.doc, doc);
            assert_eq!(state.history.past.len(), undo);
            assert_eq!(state.selection.anchor, NodeId::new("b1"));
            host.editor_state_mut().editor_ui.dismiss_toast();
        }

        // Another writer in the middle of the drag stays.
        drag(&mut host, "b1", (730.0, 275.0), (500.0, 310.0));
        let state = host.editor_state_mut();
        let other = state.doc.children.iter_mut().find(|n| n.id_str() == "box");
        other.unwrap().base_mut().name = Some("agent".into());
        state.mark_document_changed();
        let builds = host.canvas_drop.builds();
        let (x, y) = screen(&host, 505.0, 310.0);
        host.apply_cursor_move(x, y);
        assert_eq!(
            host.canvas_drop.builds(),
            builds + 1,
            "the old index is gone"
        );
        release(&mut host);
        let other = doc.children.iter_mut().find(|n| n.id_str() == "box");
        other.unwrap().base_mut().name = Some("agent".into());
        assert_eq!(host.editor_state().doc, doc);
    };
    std::thread::Builder::new()
        .stack_size(DOCUMENT_STACK_BYTES)
        .spawn(test)
        .unwrap()
        .join()
        .unwrap();
}
