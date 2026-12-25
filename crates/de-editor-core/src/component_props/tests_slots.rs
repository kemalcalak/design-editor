//! Slots (#376): declare, fill by name, add, reset, survive master edits,
//! exposure through a nested instance, cycles, nesting and old documents.

use jian_ops_schema::component_props::PropertyBinding;
use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;
use serde_json::{json, Value};

use super::slots::{slot_field, slot_type};
use super::{ComponentPropertyCommand, PropertyUpsert, PropsError, SlotEdit, SlotWrite};
use crate::component_backing::find_node_in_document;
use crate::pen_node_ext::PenNodeExt;
use crate::ref_resolve::resolve_refs_for_canvas;
use crate::{EditorCommand, EditorState, InstanceEdit, NodeId};

/// `card` has two slots, `panel` nests a card and exposes its `actions`.
const DOC: &str = r##"{
  "version": "1.0.0",
  "children": [],
  "pages": [
    {"id": "p1", "name": "Screen", "children": [
      {"type": "ref", "id": "c1", "ref": "card"},
      {"type": "ref", "id": "c2", "ref": "card"},
      {"type": "ref", "id": "p", "ref": "panel"}
    ]},
    {"id": "p2", "name": "Components", "children": [
      {"type": "frame", "id": "btn", "name": "Button", "reusable": true, "width": 80, "height": 32,
       "children": [{"type": "text", "id": "btn-label", "content": "Button"}]},
      {"type": "frame", "id": "chip", "name": "Chip", "reusable": true, "width": 40, "height": 20},
      {"type": "frame", "id": "card", "name": "Card", "reusable": true, "width": 300, "height": 200,
       "layout": "vertical",
       "componentProperties": {
         "actions": {"type": "slot", "bind": [{"node": "card-actions", "field": "children"}]},
         "content": {"type": "slot", "bind": [{"node": "card-content", "field": "children"}]},
         "title": {"type": "text", "bind": [{"node": "card-title", "field": "content"}]}},
       "children": [
         {"type": "text", "id": "card-title", "content": "Title"},
         {"type": "frame", "id": "card-content", "children": [
           {"type": "text", "id": "card-body", "content": "Body"}]},
         {"type": "frame", "id": "card-actions", "layout": "horizontal", "slot": ["btn"],
          "children": [{"type": "ref", "id": "card-ok", "ref": "btn"}]}]},
      {"type": "frame", "id": "panel", "name": "Panel", "reusable": true, "width": 400, "height": 300,
       "componentProperties": {
         "footer": {"type": "slot", "bind": [{"node": "inner", "field": "props.actions"}]}},
       "children": [{"type": "ref", "id": "inner", "ref": "card"}]}
    ]}
  ]
}"##;

pub(super) fn state() -> EditorState {
    EditorState::from_document(serde_json::from_str::<PenDocument>(DOC).unwrap())
}

fn nodes(value: Value) -> Vec<PenNode> {
    serde_json::from_value(value).unwrap()
}

fn button(id: &str) -> Vec<PenNode> {
    nodes(json!([{"type": "ref", "id": id, "ref": "btn"}]))
}

fn write(instance: &str, slot: &str, edit: SlotEdit) -> ComponentPropertyCommand {
    ComponentPropertyCommand::Slot(SlotWrite {
        node_id: instance.into(),
        slot: slot.into(),
        edit,
    })
}

fn insert(nodes: Vec<PenNode>) -> SlotEdit {
    SlotEdit::Insert { nodes, index: None }
}

fn descendants(state: &EditorState, id: &str) -> Value {
    match find_node_in_document(&state.doc, id) {
        Some(PenNode::Ref(reference)) => json!(reference.descendants),
        _ => panic!("{id} is no instance"),
    }
}

/// Ids of the children the rendered node `id` shows.
fn shown(state: &EditorState, id: &str) -> Vec<String> {
    let doc = resolve_refs_for_canvas(&state.doc);
    find_node_in_document(&doc, id)
        .unwrap_or_else(|| panic!("{id} renders"))
        .children()
        .into_iter()
        .flatten()
        .map(|node| node.id_str().to_string())
        .collect()
}

#[test]
fn a_slot_is_filled_by_name_added_to_and_reset() {
    let mut state = state();
    assert_eq!(shown(&state, "c1__card-actions"), ["c1__card-ok"]);
    state
        .apply_component_property(&write("c1", "actions", SlotEdit::Fill(button("x1"))))
        .unwrap();
    assert_eq!(
        descendants(&state, "c1"),
        json!({"card-actions": {"children": [{"type": "ref", "id": "x1", "ref": "btn"}]}})
    );
    state
        .apply_component_property(&write("c1", "actions", insert(button("x2"))))
        .unwrap();
    state
        .apply_component_property(&write(
            "c1",
            "actions",
            SlotEdit::Insert {
                nodes: button("x0"),
                index: Some(0),
            },
        ))
        .unwrap();
    assert_eq!(
        shown(&state, "c1__card-actions"),
        ["c1__x0", "c1__x1", "c1__x2"]
    );
    // The other instance keeps the default.
    assert_eq!(shown(&state, "c2__card-actions"), ["c2__card-ok"]);

    state
        .apply_component_property(&write("c1", "actions", SlotEdit::Reset))
        .unwrap();
    assert_eq!(descendants(&state, "c1"), Value::Null);
    assert_eq!(shown(&state, "c1__card-actions"), ["c1__card-ok"]);

    // Each write was one undo step.
    state.undo();
    assert_eq!(shown(&state, "c1__card-actions").len(), 3);
    for _ in 0..3 {
        state.undo();
    }
    assert_eq!(descendants(&state, "c1"), Value::Null);
    state.redo();
    assert_eq!(shown(&state, "c1__card-actions"), ["c1__x1"]);
}

#[test]
fn an_empty_fill_hides_the_default() {
    let mut state = state();
    state
        .apply_component_property(&write("c1", "actions", SlotEdit::Fill(Vec::new())))
        .unwrap();
    assert!(shown(&state, "c1__card-actions").is_empty());
}

#[test]
fn a_reset_keeps_the_frames_other_overrides_and_drops_the_contents_own() {
    let mut state = state();
    let patch = |path: &str, patch: &str| EditorCommand::EditInstanceDescendant {
        instance_id: NodeId::new("c1"),
        path: path.into(),
        edit: InstanceEdit::Patch {
            patch_json: patch.into(),
        },
        page_id: None,
    };
    state
        .apply_component_property(&write("c1", "actions", SlotEdit::Fill(button("x1"))))
        .unwrap();
    assert!(state.apply(patch("card-actions", r#"{"gap":12}"#)));
    assert!(state.apply(patch("x1/btn-label", r#"{"content":"Buy"}"#)));
    assert!(state.apply(patch("card-title", r#"{"content":"Mine"}"#)));
    state
        .apply_component_property(&write("c1", "actions", SlotEdit::Reset))
        .unwrap();
    assert_eq!(
        descendants(&state, "c1"),
        json!({"card-actions": {"gap": 12}, "card-title": {"content": "Mine"}})
    );
}

#[test]
fn a_filled_slot_survives_master_edits_outside_it() {
    let mut state = state();
    state
        .apply_component_property(&write("c1", "actions", SlotEdit::Fill(button("x1"))))
        .unwrap();
    let page = Some("p2".to_string());
    assert!(state.apply(EditorCommand::PatchNodeData {
        node_id: NodeId::new("card-title"),
        patch_json: r#"{"content":"New title"}"#.into(),
        page_id: page.clone(),
    }));
    assert!(state.apply(EditorCommand::DeleteNode {
        node_id: NodeId::new("card-content"),
        page_id: page.clone(),
    }));
    assert!(state.apply(EditorCommand::MoveNode {
        node_id: NodeId::new("card-actions"),
        target_parent: NodeId::new("card"),
        page_id: page,
        index: Some(0),
    }));
    // Renaming the slot keeps its content too: it lives under the frame.
    state
        .apply_component_property(&ComponentPropertyCommand::Upsert(PropertyUpsert {
            component_id: "card".into(),
            name: "buttons".into(),
            rename_from: Some("actions".into()),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(shown(&state, "c1__card-actions"), ["c1__x1"]);
    assert_eq!(shown(&state, "c1"), ["c1__card-actions", "c1__card-title"]);
    let row = &state.props_context().slot("card", "buttons").unwrap();
    assert_eq!(row.preferred, ["btn"]);
}

#[test]
fn unknown_slots_and_values_are_refused_before_anything_changes() {
    let mut state = state();
    let before = state.doc.clone();
    let error = state
        .apply_component_property(&write("c1", "footer", SlotEdit::Fill(button("x1"))))
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "component card has no slot \"footer\"; slots: actions, content"
    );
    // A property that is no slot is no slot name either.
    assert!(matches!(
        state.apply_component_property(&write("c1", "title", SlotEdit::Reset)),
        Err(PropsError::UnknownSlot { .. })
    ));
    let props = json!({"actions": []}).as_object().unwrap().clone();
    assert_eq!(
        state.apply_component_property(&ComponentPropertyCommand::SetInstanceProps {
            node_id: "c1".into(),
            props,
        }),
        Err(PropsError::SlotValue("actions".into()))
    );
    // An id another node uses.
    assert_eq!(
        state.apply_component_property(&write("c1", "actions", SlotEdit::Fill(button("c2")))),
        Err(PropsError::SlotIdTaken("c2".into()))
    );
    assert_eq!(state.doc, before);
}

#[test]
fn a_component_cannot_go_into_its_own_slot() {
    let mut state = state();
    let cycle = |state: &mut EditorState, instance: &str, content: Value| {
        let error = state
            .apply_component_property(&write(instance, "content", SlotEdit::Fill(nodes(content))))
            .unwrap_err();
        assert!(matches!(error, PropsError::SlotCycle { .. }), "{error}");
    };
    // Itself, itself in a frame, and a component that shows it.
    cycle(
        &mut state,
        "c1",
        json!([{"type": "ref", "id": "x", "ref": "card"}]),
    );
    cycle(
        &mut state,
        "c1",
        json!([{"type": "frame", "id": "w", "children": [{"type": "ref", "id": "x", "ref": "card"}]}]),
    );
    cycle(
        &mut state,
        "c1",
        json!([{"type": "ref", "id": "x", "ref": "panel"}]),
    );
    // Below a master: the panel's own card must not show the panel.
    cycle(
        &mut state,
        "inner",
        json!([{"type": "ref", "id": "x", "ref": "panel"}]),
    );
    // The path form `batch_design` writes refuses it too.
    assert!(!state.apply(EditorCommand::EditInstanceDescendant {
        instance_id: NodeId::new("c1"),
        path: "card-content".into(),
        edit: InstanceEdit::InsertChildren {
            nodes: nodes(json!([{"type": "ref", "id": "x", "ref": "card"}])),
            index: None,
        },
        page_id: None,
    }));
    // A cycle through the content another master's instance owns.
    state
        .apply_component_property(&write(
            "inner",
            "content",
            SlotEdit::Fill(nodes(json!([{"type": "ref", "id": "x", "ref": "chip"}]))),
        ))
        .unwrap();
    assert!(state
        .instance_view()
        .check_instance_insert(&NodeId::new("panel"), &NodeId::new("chip"))
        .is_err());
}

#[test]
fn content_deeper_than_the_nesting_limit_is_refused() {
    // A debug build needs a document thread's stack at the limit.
    std::thread::Builder::new()
        .stack_size(crate::nesting_depth::DOCUMENT_STACK_BYTES)
        .spawn(deep_content)
        .unwrap()
        .join()
        .unwrap();
}

fn deep_content() {
    let nested = |levels: usize| {
        let mut node = json!({"type": "frame", "id": "d0"});
        for level in 1..levels {
            node = json!({"type": "frame", "id": format!("d{level}"), "children": [node]});
        }
        nodes(json!([node]))
    };
    let mut state = state();
    let before = state.doc.clone();
    let max = crate::nesting_depth::MAX_NODE_DEPTH;
    let error = state
        .apply_component_property(&write("c1", "content", SlotEdit::Fill(nested(max))))
        .unwrap_err();
    assert!(error.to_string().contains("content"), "{error}");
    assert_eq!(state.doc, before);
    state
        .apply_component_property(&write("c1", "content", SlotEdit::Fill(nested(max - 2))))
        .unwrap();
}

#[test]
fn an_exposed_slot_fills_the_nested_instance() {
    let mut state = state();
    state
        .apply_component_property(&write("p", "footer", SlotEdit::Fill(button("x1"))))
        .unwrap();
    assert_eq!(shown(&state, "p__inner__card-actions"), ["p__inner__x1"]);
    // The nested instance's own slots answer to `nestedId/slotName`.
    state
        .apply_component_property(&write("p", "inner/actions", insert(button("x2"))))
        .unwrap();
    assert_eq!(
        shown(&state, "p__inner__card-actions"),
        ["p__inner__x1", "p__inner__x2"]
    );
}

#[test]
fn slots_of_an_instance_inside_a_slot_fill_too() {
    let mut state = state();
    // `inner2` arrives with a filled slot of its own.
    let filled = json!([{"type": "ref", "id": "k", "ref": "panel", "descendants": {
        "inner/card-actions": {"children": [{"type": "ref", "id": "k1", "ref": "btn"}]}}}]);
    let mut doc = serde_json::to_value(&state.doc).unwrap();
    doc["pages"][1]["children"]
        .as_array_mut()
        .unwrap()
        .push(json!(
        {"type": "frame", "id": "box", "name": "Box", "reusable": true,
         "componentProperties": {"body": {"type": "slot",
            "bind": [{"node": "box-body", "field": "children"}]}},
         "children": [{"type": "frame", "id": "box-body"}]}));
    doc["pages"][0]["children"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "ref", "id": "b", "ref": "box"}));
    state = EditorState::from_document(serde_json::from_value(doc).unwrap());
    state
        .apply_component_property(&write("b", "body", SlotEdit::Fill(nodes(filled))))
        .unwrap();
    // Adding keeps what the inner instance brought.
    state
        .apply_component_property(&write("b", "k/footer", insert(button("k2"))))
        .unwrap();
    assert_eq!(
        shown(&state, "b__k__inner__card-actions"),
        ["b__k__inner__k1", "b__k__inner__k2"]
    );
    state
        .apply_component_property(&write("b", "k/footer", SlotEdit::Reset))
        .unwrap();
    assert_eq!(
        shown(&state, "b__k__inner__card-actions"),
        ["b__k__inner__card-ok"]
    );
}

#[test]
fn a_replaced_frame_keeps_its_style_while_filled_and_goes_on_reset() {
    let mut state = state();
    assert!(state.apply(EditorCommand::EditInstanceDescendant {
        instance_id: NodeId::new("c1"),
        path: "card-actions".into(),
        edit: InstanceEdit::Replace {
            node: Box::new(
                nodes(
                    json!([{"type": "frame", "id": "own", "gap": 9, "children": [
                    {"type": "text", "id": "own-text", "content": "x"}]}])
                )
                .remove(0),
            ),
        },
        page_id: None,
    }));
    state
        .apply_component_property(&write("c1", "actions", insert(button("x1"))))
        .unwrap();
    assert_eq!(shown(&state, "c1__own"), ["c1__own-text", "c1__x1"]);
    state
        .apply_component_property(&write("c1", "actions", SlotEdit::Reset))
        .unwrap();
    assert_eq!(shown(&state, "c1__card-actions"), ["c1__card-ok"]);
}

fn declare(upsert: PropertyUpsert) -> ComponentPropertyCommand {
    ComponentPropertyCommand::Upsert(PropertyUpsert {
        component_id: "card".into(),
        ..upsert
    })
}

fn bind(node: &str) -> Option<Vec<PropertyBinding>> {
    Some(vec![PropertyBinding {
        node: node.into(),
        field: slot_field(),
    }])
}

#[test]
fn a_slot_is_declared_with_preferred_components_and_default_content() {
    let mut state = state();
    let mut doc = serde_json::to_value(&state.doc).unwrap();
    doc["pages"][1]["children"][2]["children"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "frame", "id": "card-media"}));
    state = EditorState::from_document(serde_json::from_value(doc).unwrap());
    let before = state.doc.clone();
    state
        .apply_component_property(&declare(PropertyUpsert {
            name: "media".into(),
            kind: Some(slot_type()),
            bind: bind("card-media"),
            preferred: Some(vec!["chip".into()]),
            default: Some(json!([{"type": "ref", "id": "c1", "ref": "chip"}])),
            ..Default::default()
        }))
        .unwrap();
    let Some(PenNode::Frame(frame)) = find_node_in_document(&state.doc, "card-media") else {
        panic!("frame");
    };
    assert_eq!(frame.slot.as_deref(), Some(&["chip".to_string()][..]));
    let default = &frame.children.as_ref().unwrap()[0];
    // Default content gets ids of its own.
    assert_ne!(default.id_str(), "c1");
    let summary = super::slot_summaries(
        state.props_context(),
        find_node_in_document(&state.doc, "card").unwrap(),
    );
    assert_eq!(
        summary[2],
        json!({"name": "media", "node": "card-media",
               "preferred": [{"id": "chip", "name": "Chip"}],
               "default": [{"id": default.id_str(), "type": "ref", "ref": "chip"}]})
    );
    state.undo();
    assert_eq!(state.doc, before);
}

#[test]
fn bad_slot_declarations_name_their_reason() {
    let state = state();
    let refuse = |upsert: PropertyUpsert| {
        declare(PropertyUpsert {
            name: if upsert.name.is_empty() {
                "extra".into()
            } else {
                upsert.name.clone()
            },
            kind: Some(slot_type()),
            ..upsert
        })
        .check(state.props_context())
        .unwrap_err()
        .to_string()
    };
    assert!(refuse(PropertyUpsert::default()).contains("exactly one frame"));
    let bad = |node: &str| PropertyUpsert {
        bind: bind(node),
        ..Default::default()
    };
    assert!(refuse(bad("card-title")).contains("a slot binds a frame"));
    assert!(refuse(bad("card")).contains("a slot binds a frame"));
    assert!(refuse(bad("card-actions")).contains("already binds"));
    assert!(refuse(bad("btn-label")).contains("not inside component"));
    let actions = |upsert: PropertyUpsert| PropertyUpsert {
        name: "actions".into(),
        ..upsert
    };
    assert!(refuse(actions(PropertyUpsert {
        preferred: Some(vec!["nope".into()]),
        ..Default::default()
    }))
    .contains("no component"));
    assert!(refuse(actions(PropertyUpsert {
        default: Some(json!([{"type": "ref", "id": "x", "ref": "card"}])),
        ..Default::default()
    }))
    .contains("contain itself"));
    assert!(refuse(actions(PropertyUpsert {
        default: Some(json!("text")),
        ..Default::default()
    }))
    .contains("array of nodes"));
}

#[test]
fn a_filled_slot_does_not_move_and_removing_it_keeps_the_content() {
    let mut state = state();
    state
        .apply_component_property(&write("c1", "actions", SlotEdit::Fill(button("x1"))))
        .unwrap();
    assert_eq!(super::instances_setting(&state.doc, "card", "actions"), 1);
    state
        .apply_component_property(&ComponentPropertyCommand::Remove {
            component_id: "card".into(),
            name: "content".into(),
        })
        .unwrap();
    let rebind = declare(PropertyUpsert {
        name: "actions".into(),
        bind: bind("card-content"),
        ..Default::default()
    });
    assert_eq!(
        state.apply_component_property(&rebind),
        Err(PropsError::SlotInUse {
            name: "actions".into(),
            instances: 1
        })
    );
    state
        .apply_component_property(&write("c1", "actions", SlotEdit::Reset))
        .unwrap();
    state.apply_component_property(&rebind).unwrap();
    // The preferred list moved along.
    let list = |state: &EditorState, id: &str| match find_node_in_document(&state.doc, id) {
        Some(PenNode::Frame(frame)) => frame.slot.clone(),
        _ => None,
    };
    assert_eq!(list(&state, "card-actions"), None);
    assert_eq!(list(&state, "card-content"), Some(vec!["btn".into()]));

    state
        .apply_component_property(&write("c1", "actions", SlotEdit::Fill(button("x1"))))
        .unwrap();
    state
        .apply_component_property(&ComponentPropertyCommand::Remove {
            component_id: "card".into(),
            name: "actions".into(),
        })
        .unwrap();
    assert_eq!(shown(&state, "c1__card-content"), ["c1__x1"]);
}

#[test]
fn old_documents_open_render_and_save_unchanged() {
    // A `slot` list without a property, content by frame id, and pen.dev's
    // empty shell filled with inline children.
    let source = json!({
      "version": "1.0.0",
      "children": [
        {"type": "frame", "id": "m", "reusable": true, "children": [
          {"type": "frame", "id": "hole", "slot": ["anything", "gone"], "children": [
            {"type": "text", "id": "t", "content": "Default"}]}]},
        {"type": "frame", "id": "shell", "reusable": true, "slot": []},
        {"type": "ref", "id": "i", "ref": "m", "descendants": {
          "hole": {"children": [{"type": "text", "id": "own", "content": "Own"}]}}},
        {"type": "ref", "id": "s", "ref": "shell", "children": [
          {"type": "text", "id": "inline", "content": "Inline"}]}
      ]
    });
    let doc: PenDocument = serde_json::from_value(source.clone()).unwrap();
    let mut state = EditorState::from_document(doc.clone());
    assert_eq!(shown(&state, "i__hole"), ["i__own"]);
    assert_eq!(shown(&state, "s"), ["s__inline"]);
    assert_eq!(state.doc, doc);
    let saved = serde_json::to_value(&state.doc).unwrap();
    assert_eq!(saved["children"], source["children"]);
    // No property, no slot by name, and nothing to lint.
    assert!(state
        .apply_component_property(&write("i", "hole", SlotEdit::Reset))
        .is_err());
    assert!(super::non_preferred_content(state.props_context()).is_empty());
}

#[test]
fn only_components_outside_the_preferred_list_are_reported() {
    let mut state = state();
    state
        .apply_component_property(&write(
            "c1",
            "actions",
            SlotEdit::Fill(nodes(json!([
                {"type": "ref", "id": "x1", "ref": "btn"},
                {"type": "text", "id": "x2", "content": "or"},
                {"type": "frame", "id": "x3", "children": [{"type": "ref", "id": "x4", "ref": "chip"}]}
            ]))),
        ))
        .unwrap();
    // `content` prefers nothing.
    state
        .apply_component_property(&write(
            "c1",
            "content",
            SlotEdit::Fill(nodes(json!([{"type": "ref", "id": "x5", "ref": "chip"}]))),
        ))
        .unwrap();
    state
        .apply_component_property(&write(
            "p",
            "inner/actions",
            SlotEdit::Fill(nodes(json!([{"type": "ref", "id": "x6", "ref": "chip"}]))),
        ))
        .unwrap();
    let found = super::non_preferred_content(state.props_context());
    let brief: Vec<_> = found
        .iter()
        .map(|f| {
            (
                f.instance_id.as_str(),
                f.slot.as_str(),
                f.content_id.as_str(),
                f.component_id.as_str(),
            )
        })
        .collect();
    assert_eq!(
        brief,
        [
            ("c1", "actions", "x4", "chip"),
            ("p", "footer", "x6", "chip")
        ]
    );
}

#[test]
fn a_refused_drop_leaves_the_node_in_its_place() {
    use super::SlotDrop;
    use crate::drag_mutators::DragDropTarget;
    let doc = serde_json::json!({"version":"1.0.0","children":[
        {"type":"frame","id":"card","reusable":true,"width":100,"height":100,
         "componentProperties":{"body":{"type":"slot",
            "bind":[{"node":"hole","field":"children"}]}},
         "children":[{"type":"frame","id":"hole"}]},
        {"type":"frame","id":"box","width":300,"height":300,"children":[
            {"type":"ref","id":"a","ref":"card"},
            {"type":"ref","id":"b","ref":"card","x":7,"y":9}]}]});
    let mut state =
        EditorState::from_document(jian_ops_schema::load_str(&doc.to_string()).unwrap().value);
    let before = serde_json::to_value(&state.doc).unwrap();
    let target = |slot: &str| {
        DragDropTarget::Slot(SlotDrop {
            instance_id: NodeId::new("a"),
            slot: slot.into(),
            index: 0,
            x: 0.0,
            y: 0.0,
        })
    };
    for slot in ["body", "nope"] {
        assert!(!state.move_node_to_drop_target(
            &NodeId::new("b"),
            target(slot),
            0.0,
            0.0,
            10.0,
            10.0
        ));
        assert_eq!(serde_json::to_value(&state.doc).unwrap(), before);
    }
}
