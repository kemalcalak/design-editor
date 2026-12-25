//! A kept copy must equal a fresh one after any edit, and never leak a
//! call's own changes into the next call.

use super::*;
use de_editor_core::request_snapshot::{narrowed_snapshot, shared_snapshot};
use de_editor_core::{EditorCommand, EditorState, NodeId, PenNodeExt};
use serde_json::json;

fn editor() -> EditorState {
    let board = |id: &str| {
        json!({"type": "frame", "id": id, "width": 100, "height": 100, "children": [
            {"type": "rectangle", "id": format!("{id}-box"), "width": 10, "height": 10}]})
    };
    let doc = json!({"version": "1.0", "children": [], "pages": [
        {"id": "p1", "name": "One", "children": [board("a"), board("b"), board("c")]},
        {"id": "p2", "name": "Two", "children": [board("d")]}]});
    EditorState::from_document(serde_json::from_value(doc).expect("document"))
}

fn rename(id: &str, page: &str) -> EditorCommand {
    EditorCommand::PatchNodeData {
        node_id: NodeId::new(id),
        patch_json: r#"{"name":"Edited"}"#.into(),
        page_id: Some(page.into()),
    }
}

#[test]
fn a_kept_copy_follows_every_edit() {
    let mut live = editor();
    let copy = DocumentCopy::default();
    let edits: Vec<fn(&mut EditorState)> = vec![
        |_| {},
        |state| assert!(state.apply(rename("a-box", "p1"))),
        |state| assert!(state.apply(rename("d", "p2"))),
        // A new root in front shifts every slot.
        |state| {
            let root = state.active_children()[0].clone();
            state.active_children_mut().insert(0, root);
            state.active_children_mut()[0].base_mut().id = "front".into();
        },
        |state| state.active_children_mut().reverse(),
        |state| drop(state.active_children_mut().remove(1)),
        |state| {
            let twin = state.active_children()[0].clone();
            state.active_children_mut().push(twin);
        },
        |state| state.doc.pages.as_mut().expect("pages").reverse(),
        |state| drop(state.doc.pages.as_mut().expect("pages").pop()),
        |state| state.doc.name = Some("Renamed".into()),
        |state| {
            state.commit_history();
            state.active_children_mut().reverse();
        },
        |state| assert!(state.apply(EditorCommand::Undo)),
        |state| {
            let children = state.doc.pages.take().expect("pages")[0].children.clone();
            state.doc.children = children;
        },
        |state| *state = editor(),
    ];
    let mut anchor = None;
    for (step, edit) in edits.into_iter().enumerate() {
        edit(&mut live);
        let snapshot = shared_snapshot(&mut live, anchor.as_ref());
        anchor = Some(snapshot.shared_doc().clone());
        let got = copy.materialize(snapshot);
        let fresh = narrowed_snapshot(&mut live);
        assert_eq!(got.doc, fresh.doc, "step {step}");
        assert_eq!(got.document_revision(), fresh.document_revision());
        assert_eq!(got.history.past.len(), fresh.history.past.len());
        assert_eq!(got.ui.active_page_index, fresh.ui.active_page_index);
    }
}

#[test]
fn a_calls_own_writes_stay_out_of_the_kept_copy() {
    let mut live = editor();
    let copy = DocumentCopy::default();
    let snapshot = shared_snapshot(&mut live, None);
    let anchor = snapshot.shared_doc().clone();
    let mut call = copy.materialize(snapshot);
    assert!(call.apply(rename("a-box", "p1")));
    assert_ne!(call.doc, live.doc);
    drop(call);
    let next = copy.materialize(shared_snapshot(&mut live, Some(&anchor)));
    assert_eq!(next.doc, live.doc);
}

#[test]
fn an_idle_copy_is_let_go() {
    let copy = DocumentCopy::default();
    drop(copy.materialize(shared_snapshot(&mut editor(), None)));
    copy.expire_idle();
    assert!(copy.is_kept(), "a burst keeps it");
    std::thread::sleep(Duration::from_millis(2));
    copy.expire_after(Duration::ZERO);
    assert!(!copy.is_kept());
}

#[test]
fn a_trials_document_is_let_go_with_the_copy() {
    let copy = DocumentCopy::default();
    let mut call = copy.materialize(shared_snapshot(&mut editor(), None));
    assert!(call.apply(rename("a-box", "p1")));
    copy.expire_after(Duration::ZERO);
    assert!(!copy.is_kept());
    // This call outlived the copy: its trial comes back afterwards.
    drop(call);
    copy.expire_idle();
    assert!(
        copy.spare.take_all().is_none(),
        "nothing keeps a spare alone"
    );

    drop(copy.materialize(shared_snapshot(&mut editor(), None)));
    let mut call = copy.materialize(shared_snapshot(&mut editor(), None));
    assert!(call.apply(rename("a-box", "p1")));
    drop(call);
    copy.expire_idle();
    assert!(copy.is_kept(), "a burst keeps both");
    std::thread::sleep(Duration::from_millis(2));
    copy.expire_after(Duration::ZERO);
    assert!(copy.spare.take_all().is_none());
}
