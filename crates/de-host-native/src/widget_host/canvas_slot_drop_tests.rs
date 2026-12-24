//! Dropping component instances into an instance's slot frame (#376): the
//! press, move, release path of the native host.

use super::WidgetHostNative;
use de_editor_core::{NodeId, PenNodeExt};
use jian_ops_schema::node::PenNode;
use serde_json::{json, Value};

const VIEWPORT_W: f32 = 1440.0;
const VIEWPORT_H: f32 = 900.0;

/// `c1` shows a card at (400, 60, 240×200) whose `actions` slot frame
/// covers its top half. `b1` / `b2` are button instances beside it, `c2`
/// another card, `box` a plain shape. The masters are out of the way.
fn doc(layout: &str) -> String {
    json!({"version":"1.0.0","children":[
        {"type":"ref","id":"c1","ref":"card","x":400,"y":60},
        {"type":"ref","id":"b1","ref":"btn","x":700,"y":60},
        {"type":"ref","id":"b2","ref":"btn","x":700,"y":120},
        {"type":"ref","id":"c2","ref":"card","x":700,"y":300},
        {"type":"rectangle","id":"box","x":820,"y":60,"width":40,"height":40,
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
    drag(&mut host, "b1", (730.0, 75.0), (500.0, 110.0));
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
    drag(&mut host, "b2", (730.0, 135.0), (402.0, 110.0));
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
    drag(&mut host, "b1", (730.0, 75.0), (500.0, 110.0));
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
    for (id, from) in [("c2", (820.0, 450.0)), ("box", (840.0, 80.0))] {
        // Its centre ends inside the slot frame.
        let grab = if id == "c2" {
            (500.0, 160.0)
        } else {
            (500.0, 110.0)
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
    let (x, y) = screen(&host, 730.0, 75.0);
    host.start_node_drag(x, y);
    let (x, y) = screen(&host, 500.0, 80.0);
    host.apply_cursor_move(x, y);
    release(&mut host);
    assert_eq!(ids(&host).len(), 2, "{:?}", ids(&host));
    assert!(!on_page(&host, "b1") && !on_page(&host, "b2"));
    assert_eq!(host.editor_state().selection_count(), 2);
    host.editor_state_mut().undo();
    assert!(content(&host).is_empty());
}
