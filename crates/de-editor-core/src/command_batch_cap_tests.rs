//! A batch at the undo cap (#502): every step a sub-command records evicts
//! an old one there, so the batch must not read its own steps off the length
//! of the user's history.

#![cfg(test)]

use crate::command::EditorCommand;
use crate::history::HISTORY_CAP;
use crate::node_id::NodeId;
use crate::test_support::{frame, rect, state_with};
use crate::{EditorState, InstanceCommand};

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#ff0000"/></svg>"##;

fn import_svg() -> EditorCommand {
    EditorCommand::ImportSvg {
        svg: SVG.into(),
        x: 0,
        y: 0,
        target_parent: NodeId::NONE,
        page_id: None,
    }
}

fn kit_insert() -> EditorCommand {
    EditorCommand::InstantiateKitComponent {
        kit_id: "shadcn-ui".into(),
        component_id: "shadcn-badge".into(),
        doc_x: None,
        doc_y: None,
        target_parent: NodeId::NONE,
        page_id: None,
        overrides_json: None,
        detach: false,
    }
}

fn instance_insert() -> EditorCommand {
    EditorCommand::Instance(Box::new(InstanceCommand::Insert {
        component_id: NodeId::new("master"),
        parent: NodeId::NONE,
        x: None,
        y: None,
        descendants_json: None,
        page_id: None,
    }))
}

fn missing_delete() -> EditorCommand {
    EditorCommand::DeleteNode {
        node_id: NodeId::new("missing"),
        page_id: None,
    }
}

/// The commands that record an undo step of their own, by name.
fn self_recording() -> Vec<(&'static str, EditorCommand)> {
    vec![
        ("svg import", import_svg()),
        ("kit insert", kit_insert()),
        ("instance insert", instance_insert()),
    ]
}

/// A document with a component `master` and `steps` undo steps, each a
/// one-pixel nudge of `box`.
fn state_with_steps(steps: usize) -> EditorState {
    let mut state = state_with(vec![
        frame("master", "Master", 0.0, 0.0, 40.0, 40.0, vec![]),
        rect("box", "Box", 100.0, 0.0, 10.0, 10.0),
    ]);
    state.set_single_selection(NodeId::new("master"));
    assert!(state.apply(EditorCommand::CreateComponent {
        node_id: NodeId::new("master"),
        name: "Master".into(),
    }));
    state.set_single_selection(NodeId::new("box"));
    state.history = Default::default();
    for _ in 0..steps {
        assert!(state.apply(EditorCommand::NudgeSelected { dx: 1, dy: 0 }));
    }
    assert_eq!(state.history.past.len(), steps);
    state
}

fn doc_json(state: &EditorState) -> String {
    serde_json::to_string(&state.doc).unwrap()
}

/// The documents undo steps through, newest first.
fn undo_documents(state: &EditorState) -> Vec<String> {
    let mut state = state.clone();
    let mut documents = Vec::new();
    while state.undo() {
        documents.push(doc_json(&state));
    }
    documents
}

#[test]
fn an_accepted_batch_is_one_undo_step_at_any_history_length() {
    for steps in [0, 10, HISTORY_CAP - 1, HISTORY_CAP] {
        for (name, command) in self_recording() {
            let mut state = state_with_steps(steps);
            let before = doc_json(&state);
            let older = undo_documents(&state);
            assert!(
                state.apply(EditorCommand::Batch {
                    commands: vec![command.clone(), command],
                }),
                "{name}"
            );
            let after = doc_json(&state);
            assert_ne!(after, before, "{name}");

            // One step more; at the cap that costs exactly the oldest one.
            let mut expected = vec![before.clone()];
            expected.extend(older);
            expected.truncate(HISTORY_CAP);
            assert!(
                undo_documents(&state) == expected,
                "{name} after {steps} steps: undo must hold the batch once, then the user's steps"
            );

            assert!(state.undo());
            assert!(state.redo(), "{name}");
            assert!(doc_json(&state) == after, "{name}: redo brings it back");
            assert!(!state.redo(), "{name}: the batch is one redo step");
        }
    }
}

#[test]
fn a_refused_batch_leaves_undo_and_redo_alone_at_any_history_length() {
    for steps in [0, 10, HISTORY_CAP] {
        for (name, command) in self_recording() {
            let mut state = state_with_steps(steps);
            let before = doc_json(&state);
            let past = state.history.past.clone();
            assert!(!state.apply(EditorCommand::Batch {
                commands: vec![command.clone(), command, missing_delete()],
            }));
            assert!(doc_json(&state) == before, "{name}: rolled back");
            assert!(state.history.past == past, "{name} after {steps} steps");
        }
    }
}

/// Editing alone never fills undo to the cap with a redo left over, so the
/// oldest step is doubled to set that up.
#[test]
fn a_refused_batch_keeps_redo_next_to_a_full_undo_stack() {
    for (name, command) in self_recording() {
        let mut state = state_with_steps(HISTORY_CAP);
        let after = doc_json(&state);
        assert!(state.undo());
        let oldest = state.history.past[0].clone();
        state.history.past.push_front(oldest);
        let (past, future) = (state.history.past.clone(), state.history.future.clone());
        assert_eq!((past.len(), future.len()), (HISTORY_CAP, 1));

        assert!(!state.apply(EditorCommand::Batch {
            commands: vec![command.clone(), command, missing_delete()],
        }));
        assert!(state.history.past == past, "{name}");
        assert!(state.history.future == future, "{name}");
        assert!(state.redo());
        assert!(doc_json(&state) == after, "{name}");
    }
}

/// More steps inside one batch than the history holds.
#[test]
fn a_batch_longer_than_the_cap_is_still_one_step() {
    let mut state = state_with_steps(5);
    let mut expected = vec![doc_json(&state)];
    expected.extend(undo_documents(&state));
    assert!(state.apply(EditorCommand::Batch {
        commands: vec![import_svg(); HISTORY_CAP + 5],
    }));
    assert!(undo_documents(&state) == expected);
}

/// The steps a batch drops again share their nodes with the document it
/// started from, not a second copy each.
#[test]
fn a_batch_with_an_empty_history_leaves_one_sharing_step() {
    let mut state = state_with_steps(0);
    let hint = crate::history_snapshot::SharedDoc::capture(&state.doc, None);
    let shared = hint.root_children()[0].clone();
    assert!(state.with_history_sharing(Some(hint), |state| {
        state.apply(EditorCommand::Batch {
            commands: vec![import_svg(), import_svg()],
        })
    }));
    assert_eq!(state.history.past.len(), 1);
    let step = &state.history.past[0];
    assert!(std::sync::Arc::ptr_eq(
        &step.doc.root_children()[0],
        &shared
    ));
}

/// A batch that only selects is no document edit: like a lone selection it
/// records no step, and it must not cost the redo stack.
#[test]
fn a_selection_only_batch_keeps_undo_and_redo() {
    let mut state = state_with_steps(3);
    assert!(state.undo());
    let (past, future) = (state.history.past.clone(), state.history.future.clone());
    assert!(state.apply(EditorCommand::Batch {
        commands: vec![EditorCommand::SetSelection {
            node_id: NodeId::new("master"),
        }],
    }));
    assert!(state.history.past == past);
    assert!(state.history.future == future);
}
