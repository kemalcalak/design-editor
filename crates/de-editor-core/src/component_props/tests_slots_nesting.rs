//! Slot content against the nesting limit (#511): it is drawn where the
//! slot's frame stands in the master, wherever the instance is.

use serde_json::{json, Value};

use super::slots::slot_type;
use super::{ComponentPropertyCommand, PropertyUpsert, PropsError, SlotEdit, SlotWrite};
use crate::nesting_depth::{cut_instances, NestingRefusal, DOCUMENT_STACK_BYTES};
use crate::{EditorCommand, EditorState, NodeId};

/// `levels` frames over each other around `inner`: `id`, `id-2`, …
fn frames(id: &str, levels: usize, inner: Value) -> Value {
    let wrap = |inner: Value, level: usize| {
        let id = match level {
            1 => id.to_string(),
            _ => format!("{id}-{level}"),
        };
        let children = if inner.is_null() {
            json!([])
        } else {
            json!([inner])
        };
        json!({"type":"frame","id":id,"children":children})
    };
    (1..=levels).rev().fold(inner, wrap)
}

fn component(id: &str, levels: usize) -> Value {
    let mut root = frames(id, levels, Value::Null);
    root["reusable"] = true.into();
    root
}

/// A component `id` whose slot `body` is its frame on level `levels`.
fn with_slot(id: &str, levels: usize) -> Value {
    let mut root = component(id, levels);
    root["componentProperties"] = json!({"body":{"type":"slot",
        "bind":[{"node":format!("{id}-{levels}"),"field":"children"}]}});
    root
}

fn instance(id: &str, of: &str) -> Value {
    json!({"type":"ref","id":id,"ref":of})
}

/// `c` shows `card` on the page, `deep` one below 30 frames.
fn state() -> EditorState {
    let doc = json!({"version":"1.0.0","children":[
        with_slot("card", 40), with_slot("cup", 40),
        component("small", 2), component("half", 60), component("tall", 90),
        instance("c", "card"), frames("board", 30, instance("deep", "card")),
    ]});
    EditorState::from_document(serde_json::from_value(doc).expect("document"))
}

fn slot(node: &str, slot: &str, edit: SlotEdit) -> EditorCommand {
    EditorCommand::ComponentProperty(Box::new(ComponentPropertyCommand::Slot(SlotWrite {
        node_id: node.into(),
        slot: slot.into(),
        edit,
    })))
}

fn fill(node: &str, path: &str, id: &str, of: &str) -> EditorCommand {
    let nodes = serde_json::from_value(json!([instance(id, of)])).expect("nodes");
    slot(node, path, SlotEdit::Fill(nodes))
}

fn assert_refused(state: &mut EditorState, command: EditorCommand) {
    let what = format!("{command:?}");
    let (before, revision) = (state.doc.clone(), state.document_revision());
    let undo = state.history.past.len();
    assert!(!state.apply(command), "{what}");
    assert_eq!(
        state.nesting_refusal(),
        Some(NestingRefusal::Instances),
        "{what}"
    );
    assert_eq!(state.doc, before, "{what}");
    assert_eq!(state.document_revision(), revision, "{what}");
    assert_eq!(state.history.past.len(), undo, "{what}");
}

fn assert_applied(state: &mut EditorState, command: EditorCommand) {
    let what = format!("{command:?}");
    let undo = state.history.past.len();
    assert!(state.apply(command), "{what}");
    assert_eq!(state.nesting_refusal(), None, "{what}");
    assert_eq!(state.history.past.len(), undo + 1, "{what}");
    assert_eq!(cut_instances(&state.doc), [""; 0], "{what}");
}

fn on_document_stack(test: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(DOCUMENT_STACK_BYTES)
        .spawn(test)
        .expect("spawn")
        .join()
        .expect("fits the document stack");
}

#[test]
fn a_fill_counts_from_where_the_slot_is_drawn() {
    on_document_stack(|| {
        let mut state = state();
        // 40 + 90, and 30 + 40 + 60.
        assert_refused(&mut state, fill("c", "body", "x", "tall"));
        assert_refused(&mut state, fill("deep", "body", "x", "half"));
        assert_applied(&mut state, fill("c", "body", "x", "half"));
        assert_applied(&mut state, fill("deep", "body", "y", "small"));
        let more = serde_json::from_value(json!([instance("z", "tall")])).expect("nodes");
        let insert = |nodes| SlotEdit::Insert { nodes, index: None };
        assert_refused(&mut state, slot("c", "body", insert(more)));
        assert_applied(&mut state, slot("c", "body", SlotEdit::Reset));
        // In a batch the good line goes back with the refused one.
        let commands = vec![
            fill("c", "body", "x", "small"),
            fill("deep", "body", "w", "half"),
        ];
        assert_refused(&mut state, EditorCommand::Batch { commands });
    });
}

/// The limit found here is where the canvas starts to leave content out.
#[test]
fn the_deepest_fill_is_drawn_whole_and_one_more_is_not() {
    on_document_stack(|| {
        for (levels, fits) in [(88, true), (89, false)] {
            let mut state = state();
            state
                .doc
                .children
                .push(serde_json::from_value(component("edge", levels)).expect("component"));
            let mut state = EditorState::from_document(state.doc);
            let command = fill("c", "body", "x", "edge");
            if fits {
                assert_applied(&mut state, command);
            } else {
                assert_refused(&mut state, command);
            }
            // The same by hand, as an opened file may hold it.
            let mut json = serde_json::to_value(&state.doc).expect("json");
            json["children"][5]["descendants"] =
                json!({"card-40":{"children":[instance("x", "edge")]}});
            let doc = serde_json::from_value(json).expect("document");
            assert_eq!(cut_instances(&doc).is_empty(), fits, "{levels}");
            let shown = crate::ref_resolve::resolve_refs_for_canvas(&doc);
            let depth = crate::nesting_depth::document_depth(&shown);
            assert_eq!(depth, 128, "{levels}");
            let last = serde_json::to_string(&shown.children[5]).expect("json");
            assert_eq!(last.contains(&format!("edge-{levels}\"")), fits, "{levels}");
        }
    });
}

/// A slot of an instance that is itself in a slot: 40 + 40 levels down.
#[test]
fn a_slot_inside_slot_content_counts_both() {
    on_document_stack(|| {
        let mut state = state();
        assert_applied(&mut state, fill("c", "body", "in", "cup"));
        assert_refused(&mut state, fill("c", "in/body", "x", "half"));
        assert_applied(&mut state, fill("c", "in/body", "x", "small"));
    });
}

#[test]
fn a_default_counts_wherever_the_component_is_shown() {
    on_document_stack(|| {
        let mut state = state();
        let default = |of: &str| {
            ComponentPropertyCommand::Upsert(PropertyUpsert {
                component_id: "card".into(),
                name: "body".into(),
                kind: Some(slot_type()),
                default: Some(json!([instance("d", of)])),
                ..PropertyUpsert::default()
            })
        };
        // Fits in the component, not in the instance on level 31.
        let error = state.apply_component_property(&default("half"));
        let error = error.expect_err("refused");
        assert!(matches!(
            error,
            PropsError::TooDeep {
                refusal: NestingRefusal::Instances,
                ..
            }
        ));
        let command = |of| EditorCommand::ComponentProperty(Box::new(default(of)));
        assert_refused(&mut state, command("half"));
        assert_applied(&mut state, command("small"));
        // A reset shows the default again, which was checked then.
        assert_applied(&mut state, fill("deep", "body", "y", "small"));
        assert_applied(&mut state, slot("deep", "body", SlotEdit::Reset));
    });
}

#[test]
fn a_drop_into_a_slot_is_refused_with_its_reason() {
    on_document_stack(|| {
        for (of, fits) in [("tall", false), ("small", true)] {
            let mut state = state();
            let node = serde_json::from_value(instance("x", of)).expect("node");
            state.doc.children.push(node);
            state.set_single_selection(NodeId::new("x"));
            let before = state.doc.clone();
            let drop = super::SlotDrop {
                instance_id: NodeId::new("c"),
                slot: "body".into(),
                index: 0,
                x: 0.0,
                y: 0.0,
            };
            let moved =
                state.keep_instance_uses(|state| state.move_node_to_slot(&NodeId::new("x"), &drop));
            assert_eq!(moved, fits);
            assert_eq!(state.nesting_refusal().is_none(), fits);
            assert_eq!(state.doc == before, !fits);
            assert_eq!(cut_instances(&state.doc), [""; 0]);
        }
    });
}
