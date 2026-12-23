use super::*;
use crate::pen_node_ext::PenNodeExt;
use crate::test_support::{frame, rect, state_with};
use crate::EditorState;

fn board(id: &str) -> PenNode {
    let leaf = rect(&format!("{id}-leaf"), "Leaf", 1.0, 2.0, 3.0, 4.0);
    frame(id, "Board", 0.0, 0.0, 100.0, 80.0, vec![leaf])
}

/// Two pages of three boards each.
fn paged_state() -> EditorState {
    let mut state = state_with(Vec::new());
    let page = |p: usize| jian_ops_schema::page::PenPage {
        id: format!("page-{p}"),
        name: format!("Page {p}"),
        background_color: None,
        state: None,
        lifecycle: None,
        children: (0..3).map(|b| board(&format!("p{p}b{b}"))).collect(),
    };
    state.doc.pages = Some(vec![page(0), page(1)]);
    state
}

fn page_nodes(state: &mut EditorState, page: usize) -> &mut Vec<PenNode> {
    &mut state.doc.pages.as_mut().expect("pages")[page].children
}

/// Address of a node's child list: a moved subtree keeps it, a clone
/// cannot.
fn child_ptr(node: &PenNode) -> *const PenNode {
    node.children().expect("a frame").as_ptr()
}

#[test]
fn undo_and_redo_move_untouched_subtrees_and_restore_the_exact_document() {
    let mut state = paged_state();
    let before = state.doc.clone();
    state.commit_history();
    page_nodes(&mut state, 0)[1].base_mut().name = Some("Edited".into());
    let after = state.doc.clone();
    let kept = [
        child_ptr(&page_nodes(&mut state, 0)[0]),
        child_ptr(&page_nodes(&mut state, 0)[2]),
        child_ptr(&page_nodes(&mut state, 1)[1]),
    ];
    let edited = child_ptr(&page_nodes(&mut state, 0)[1]);
    let now = |state: &mut EditorState| {
        [
            child_ptr(&page_nodes(state, 0)[0]),
            child_ptr(&page_nodes(state, 0)[2]),
            child_ptr(&page_nodes(state, 1)[1]),
        ]
    };

    assert!(state.undo());
    assert_eq!(state.doc, before);
    assert_eq!(now(&mut state), kept, "untouched boards are moved");
    assert_ne!(child_ptr(&page_nodes(&mut state, 0)[1]), edited);

    assert!(state.redo());
    assert_eq!(state.doc, after);
    assert_eq!(now(&mut state), kept, "redo moves them too");
}

#[test]
fn structural_edits_round_trip() {
    type Edit = fn(&mut EditorState);
    let edits: [Edit; 7] = [
        |s| page_nodes(s, 0).reverse(),
        |s| {
            page_nodes(s, 0).remove(0);
        },
        |s| page_nodes(s, 1).insert(0, board("new")),
        // A subtree moved to another page.
        |s| {
            let node = page_nodes(s, 0).remove(1);
            page_nodes(s, 1).push(node);
        },
        // Equal duplicates share one `Arc` in a capture.
        |s| {
            let copy = page_nodes(s, 0)[0].clone();
            page_nodes(s, 0).push(copy);
        },
        |s| {
            s.doc.pages.as_mut().expect("pages").remove(0);
        },
        |s| {
            s.doc.pages = None;
            s.doc.children = vec![board("single")];
        },
    ];
    let mut state = paged_state();
    let mut states = vec![state.doc.clone()];
    for edit in edits {
        state.commit_history();
        edit(&mut state);
        states.push(state.doc.clone());
    }
    for _ in 0..2 {
        for want in states.iter().rev().skip(1) {
            assert!(state.undo());
            assert_eq!(&state.doc, want);
        }
        assert!(!state.undo());
        for want in states.iter().skip(1) {
            assert!(state.redo());
            assert_eq!(&state.doc, want);
        }
        assert!(!state.redo());
    }
}

#[test]
fn a_node_shared_twice_is_moved_once_and_cloned_once() {
    let mut live = paged_state().doc;
    let node = board("twin");
    live.pages.as_mut().expect("pages")[0].children = vec![node.clone(), node];
    let wanted = SharedDoc::capture(&live, None);
    // Both live twins match the first of the anchor's by id.
    let shared = SharedDoc::capture(&live, Some(&wanted));
    let restored = wanted.materialize_reusing(live.clone(), &shared);
    assert_eq!(restored, live);
}

/// Enough boards that a step changing all of them copies on workers.
fn many_boards() -> EditorState {
    let mut state = paged_state();
    *page_nodes(&mut state, 0) = (0..90).map(|b| board(&format!("many{b}"))).collect();
    state
}

fn rename_all(state: &mut EditorState, name: &str) {
    for page in 0..2 {
        for node in page_nodes(state, page) {
            node.base_mut().name = Some(name.into());
        }
    }
}

#[test]
fn a_step_that_changed_every_board_round_trips() {
    let mut state = many_boards();
    let before = state.doc.clone();
    state.commit_history();
    rename_all(&mut state, "All");
    // One untouched board between copied ones keeps its place.
    page_nodes(&mut state, 0)[40] = before.pages.as_ref().expect("pages")[0].children[40].clone();
    page_nodes(&mut state, 0).swap(3, 70);
    let after = state.doc.clone();
    let kept = child_ptr(&page_nodes(&mut state, 0)[40]);
    for _ in 0..2 {
        assert!(state.undo());
        assert_eq!(state.doc, before);
        assert!(state.redo());
        assert_eq!(state.doc, after);
    }
    assert_eq!(child_ptr(&page_nodes(&mut state, 0)[40]), kept);
}

#[test]
fn every_step_at_the_history_cap_restores_its_document() {
    let mut state = many_boards();
    let mut docs = vec![state.doc.clone()];
    for step in 0..crate::HISTORY_CAP + 5 {
        state.commit_history();
        let name = format!("Step {step}");
        match step % 25 {
            0 => rename_all(&mut state, &name),
            1 => page_nodes(&mut state, 0).rotate_left(7),
            2 => page_nodes(&mut state, 1).push(board(&name)),
            _ => page_nodes(&mut state, 0)[step % 90].base_mut().name = Some(name),
        }
        docs.push(state.doc.clone());
    }
    assert_eq!(state.history.past.len(), crate::HISTORY_CAP);
    // The oldest five steps were dropped.
    let docs = &docs[5..];
    for want in docs.iter().rev().skip(1) {
        assert!(state.undo());
        assert!(state.doc == *want);
    }
    assert!(!state.undo());
    assert_eq!(state.history.future.len(), crate::HISTORY_CAP);
    for want in &docs[1..] {
        assert!(state.redo());
        assert!(state.doc == *want);
    }
    assert!(!state.redo());
}
