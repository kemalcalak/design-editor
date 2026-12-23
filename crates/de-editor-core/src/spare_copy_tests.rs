use super::*;
use crate::command::EditorCommand;
use crate::node_id::NodeId;
use crate::shared_state::SharedState;
use crate::state::EditorState;
use crate::test_support::{frame, rect, state_with};

/// Enough roots for the workers, each with something to change.
fn editor(roots: usize) -> EditorState {
    state_with(
        (0..roots)
            .map(|i| {
                let leaf = rect(&format!("leaf{i}"), "Leaf", 0.0, 0.0, 1.0, 1.0);
                frame(&format!("root{i}"), "Root", 0.0, 0.0, 9.0, 9.0, vec![leaf])
            })
            .collect(),
    )
}

/// Any document must come out of any other one as an exact copy.
#[test]
fn a_spare_becomes_equal_to_any_document() {
    let edits: Vec<fn(&mut EditorState)> = vec![
        |_| {},
        |state| state.active_children_mut()[0].base_mut().name = Some("Edited".into()),
        |state| {
            let children = state.active_children_mut()[1].children_mut().unwrap();
            children[0].base_mut().x = Some(7.0);
        },
        |state| state.active_children_mut().reverse(),
        |state| state.active_children_mut().truncate(5),
        |state| state.active_children_mut().clear(),
        // A root in front moves every slot by one.
        |state| {
            let front = rect("front", "Front", 0.0, 0.0, 1.0, 1.0);
            state.active_children_mut().insert(0, front);
        },
        // One id on several roots, with different content.
        |state| {
            let mut twin = state.active_children()[2].clone();
            twin.base_mut().name = Some("Twin".into());
            state.active_children_mut().insert(0, twin.clone());
            state.active_children_mut().push(twin);
        },
        |state| state.doc.name = Some("Renamed".into()),
        |state| {
            assert!(state.apply(EditorCommand::AddPage {
                name: None,
                children: None
            }))
        },
        |state| {
            let children = std::mem::take(&mut state.doc.children);
            state.doc.pages.get_or_insert_default().clear();
            state.doc.children = children;
        },
    ];
    let mut documents = Vec::new();
    for roots in [3, 90] {
        for edit in &edits {
            let mut state = editor(roots);
            edit(&mut state);
            documents.push(state.doc);
        }
    }
    for from in &documents {
        for to in &documents {
            assert_eq!(make_equal(from.clone(), to), *to);
        }
    }
}

fn rename(id: &str, name: &str) -> EditorCommand {
    EditorCommand::SetNodeName {
        node_id: NodeId::new(id),
        name: name.into(),
    }
}

#[test]
fn a_dropped_trial_is_reused_and_never_seen_by_the_next() {
    let spare = SpareCopy::default();
    let base = editor(80);
    let shared = SharedState::with_spare(base.clone(), spare.clone());
    for round in 0..3 {
        let mut trial = shared.clone();
        assert!(trial.apply(rename("leaf7", &format!("Trial {round}"))));
        assert!(spare.take().is_none(), "in use");
        assert_eq!(shared.doc, base.doc, "the shared state is untouched");
        // A copy of the trial while it holds the spare is a plain copy.
        let frozen = trial.clone();
        assert!(trial.apply(rename("leaf8", "Later")));
        assert_ne!(frozen.doc, trial.doc);
        drop((trial, frozen));
        let kept = spare.take().expect("kept for the next trial");
        assert_ne!(kept, base.doc, "as the trial left it");
        spare.give_back(kept);
        let mut next = shared.clone();
        next.begin_write_run();
        assert_eq!(next.doc, base.doc);
        assert_eq!(next.document_revision(), base.document_revision());
    }
}

#[test]
fn an_owned_state_does_not_go_back() {
    let spare = SpareCopy::default();
    let shared = SharedState::with_spare(editor(3), spare.clone());
    let mut trial = shared.clone();
    trial.begin_write_run();
    let owned = trial.into_owned();
    assert_eq!(owned.doc, shared.doc);
    assert!(spare.take().is_none());
    // And a state without a spare keeps none.
    let mut plain = SharedState::new(owned);
    let other = plain.clone();
    plain.begin_write_run();
    drop((plain, other));
    assert!(spare.take().is_none());
}
