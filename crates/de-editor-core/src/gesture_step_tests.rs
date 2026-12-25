//! Undoing a refused gesture that somebody else wrote into.

use super::*;
use crate::test_support::{rect, state_with};
use crate::EditorCommand;

fn id(id: &str) -> NodeId {
    NodeId::new(id)
}

/// `a`, `b` and `c` at the page root, `a` selected.
fn state() -> EditorState {
    let node = |id: &str, x| rect(id, "Rectangle", x, 0.0, 10.0, 10.0);
    let mut state = state_with(vec![node("a", 1.0), node("b", 20.0), node("c", 40.0)]);
    state.set_single_selection(id("a"));
    state
}

fn drag(state: &mut EditorState, step: &mut HistoryStep, by: (f64, f64)) {
    step.notice_writes(state);
    assert!(state.translate_selected(by.0, by.1));
    step.wrote(state, by);
}

/// End the gesture with a refused edit.
fn refuse(state: &mut EditorState, step: HistoryStep) -> String {
    assert!(state.finish_gesture(Some(step), 1, |state| {
        state.refuse_nesting(crate::nesting_depth::NestingRefusal::Nodes);
        false
    }));
    let toast = state.editor_ui.editor_toast.take().expect("a message");
    toast.i18n_key
}

fn update(id: &str, x: Option<i32>, name: Option<&str>) -> EditorCommand {
    EditorCommand::UpdateNode {
        node_id: NodeId::new(id),
        x,
        y: None,
        width: None,
        height: None,
        name: name.map(str::to_owned),
        fill_hex: None,
        page_id: None,
    }
}

#[test]
fn a_gesture_alone_leaves_undo_and_redo_as_they_were() {
    for steps in [2, HISTORY_CAP] {
        let mut state = state();
        for step in 0..=steps {
            state.commit_history();
            state.doc.children[2].base_mut().x = Some(step as f64);
        }
        assert!(state.undo());
        let (before, revision) = (state.doc.clone(), state.revision);
        let (past, future) = (state.history.past.clone(), state.history.future.clone());
        let mut step = state.commit_history_step();
        drag(&mut state, &mut step, (3.0, 4.0));
        drag(&mut state, &mut step, (3.0, 4.0));
        assert_eq!(refuse(&mut state, step), "nesting.refused");
        assert_eq!((state.doc.clone(), state.revision), (before, revision));
        assert_eq!(state.history.past, past);
        assert_eq!(state.history.future, future);
        assert!(state.redo());
    }
}

/// Every kind of writer: a command without an undo step, one with, and a
/// host that only marks the document.
#[test]
fn another_write_survives_a_refused_gesture() {
    let direct = |state: &mut EditorState| {
        state.doc.children[1].base_mut().name = Some("agent".into());
        state.mark_document_changed();
    };
    let bare = |state: &mut EditorState| assert!(state.apply(update("b", None, Some("agent"))));
    let stepped = |state: &mut EditorState| {
        state.commit_history();
        direct(state);
    };
    let writers: [&dyn Fn(&mut EditorState); 3] = [&direct, &bare, &stepped];
    for write in writers {
        // Before the first move, between two and after the last.
        for at in 0..3 {
            let mut state = state();
            let mut expected = state.doc.clone();
            expected.children[1].base_mut().name = Some("agent".into());
            let mut step = state.commit_history_step();
            for turn in 0..3 {
                if turn == at {
                    write(&mut state);
                }
                if turn < 2 {
                    drag(&mut state, &mut step, (0.1, 7.7));
                }
            }
            let revision = state.revision;
            assert_eq!(refuse(&mut state, step), "nesting.refused");
            assert_eq!(state.doc, expected);
            assert!(state.revision > revision, "something to save and repaint");
        }
    }
}

#[test]
fn another_write_to_the_dragged_node_survives_too() {
    let mut state = state();
    let mut step = state.commit_history_step();
    drag(&mut state, &mut step, (5.5, 5.5));
    assert!(state.apply(update("a", Some(77), Some("agent"))));
    drag(&mut state, &mut step, (0.1, 0.2));
    assert_eq!(refuse(&mut state, step), "nesting.refused");
    let base = state.doc.children[0].base();
    assert_eq!((base.x, base.y), (Some(77.0), Some(0.0)));
    assert_eq!(base.name.as_deref(), Some("agent"));
}

#[test]
fn copies_go_and_deleted_or_replaced_nodes_stay_gone() {
    let mut state = state();
    let mut step = state.commit_history_step();
    let mut next_id = 100;
    crate::host_drag_transitions::activate_node_drag(&mut state, &mut next_id, true, 1.0, 1.0);
    step.copied(&state);
    drag(&mut state, &mut step, (9.0, 9.0));
    assert_eq!(state.doc.children.len(), 4);
    assert!(state.apply(update("b", None, Some("agent"))));
    refuse(&mut state, step);
    assert_eq!(state.doc.children.len(), 3);
    assert_eq!(
        state.selection.anchor,
        id("a"),
        "the source is selected again"
    );
    assert_eq!(state.doc.children[1].base().name.as_deref(), Some("agent"));

    let mut step = state.commit_history_step();
    drag(&mut state, &mut step, (9.0, 9.0));
    assert!(state.apply(EditorCommand::DeleteNode {
        node_id: id("a"),
        page_id: None,
    }));
    assert_eq!(refuse(&mut state, step), "nesting.refused");
    assert_eq!(state.doc.children.len(), 2);

    let mut step = state.commit_history_step();
    state.set_single_selection(id("b"));
    drag(&mut state, &mut step, (9.0, 9.0));
    let other = state_with(vec![rect("b", "Other", 5.0, 0.0, 10.0, 10.0)]).doc;
    state.replace_document(other.clone());
    refuse(&mut state, step);
    assert_eq!(state.doc, other, "the gesture was in another document");
}

/// A drag lifts a node out of its frame on the way.
fn lifted() -> (EditorState, HistoryStep) {
    let frame: PenNode = serde_json::from_value(serde_json::json!({
        "type": "frame", "id": "f", "x": 100, "width": 90, "height": 90, "layout": "vertical",
        "children": [
            {"type": "frame", "id": "one", "width": 10, "height": 10},
            {"type": "frame", "id": "two", "width": "fill_container", "height": 10},
            {"type": "frame", "id": "three", "width": 10, "height": 10}]
    }))
    .expect("frame");
    let mut state = state_with(vec![frame]);
    state.set_single_selection(id("two"));
    let mut step = state.commit_history_step();
    step.notice_writes(&state);
    let root = crate::drag_mutators::DragDropTarget::PageRoot { index: 0 };
    assert!(state.move_node_to_drop_target(&id("two"), root, 300.0, 5.0, 90.0, 10.0));
    step.placed(&state);
    step.wrote(&state, (0.0, 0.0));
    drag(&mut state, &mut step, (2.5, 2.5));
    (state, step)
}

#[test]
fn a_lifted_node_goes_back_between_its_siblings() {
    let (mut state, step) = lifted();
    let inserted = EditorCommand::InsertAuthoredSubtree {
        nodes: vec![rect("agent", "Agent", 0.0, 0.0, 9.0, 9.0)],
        parent_id: id("f"),
        page_id: None,
    };
    assert!(state.apply(inserted));
    // Ahead of its old place, so the index alone would be wrong.
    assert!(state.reorder_before(id("agent"), id("one")));
    state.mark_document_changed();
    assert_eq!(refuse(&mut state, step), "nesting.refused");
    let ids: Vec<&str> = state.doc.children[0]
        .children()
        .expect("children")
        .iter()
        .map(PenNodeExt::id_str)
        .collect();
    assert_eq!(ids, ["agent", "one", "two", "three"]);
    let two = walkers::find_node(state.active_children(), &id("two")).expect("two");
    assert_eq!((two.base().x, two.base().y), (None, None));
    let filled = Some(SizingBehavior::Keyword(
        jian_ops_schema::sizing::SizingKeyword::FillContainer,
    ));
    assert_eq!(two.size().expect("frame").0, &filled);
}

#[test]
fn a_node_whose_place_is_gone_stays_and_the_message_says_so() {
    let (mut state, step) = lifted();
    assert!(state.apply(EditorCommand::DeleteNode {
        node_id: id("f"),
        page_id: None,
    }));
    let left = state.doc.clone();
    assert_eq!(refuse(&mut state, step), "nesting.notAllBack");
    assert_eq!(state.doc, left);
}

#[test]
fn a_node_another_writer_moved_stays_there() {
    let (mut state, step) = lifted();
    let elsewhere = rect("g", "Group", 0.0, 0.0, 50.0, 50.0);
    state.doc.children.push(elsewhere);
    assert!(state.apply(EditorCommand::MoveNode {
        node_id: id("two"),
        target_parent: id("g"),
        page_id: None,
        index: None,
    }));
    refuse(&mut state, step);
    let (parent, _) =
        walkers::find_parent_and_index(state.active_children(), &id("two")).expect("there");
    assert_eq!(parent, Some(id("g")));
}
