//! A run must land exactly what the same commands land one by one.

use super::*;
use crate::pen_node_ext::PenNodeExt;
use crate::test_support::{frame, rect, sample};
use crate::walkers::find_node;

fn authored(id: &str, parent: &str) -> EditorCommand {
    EditorCommand::InsertAuthoredSubtreePreservingRoots {
        nodes: vec![frame(
            id,
            "Added",
            0.0,
            0.0,
            20.0,
            20.0,
            vec![rect(&format!("{id}-child"), "Child", 0.0, 0.0, 5.0, 5.0)],
        )],
        parent_id: NodeId::new_opt(parent).unwrap_or(NodeId::NONE),
        page_id: None,
    }
}

fn insert(parent: &str) -> EditorCommand {
    EditorCommand::InsertNode {
        kind: "rect".into(),
        name: "Minted".into(),
        x: 0,
        y: 0,
        width: 10,
        height: 10,
        fill_hex: None,
        target_parent: NodeId::new_opt(parent).unwrap_or(NodeId::NONE),
        page_id: None,
    }
}

fn patch(id: &str, patch_json: &str) -> EditorCommand {
    EditorCommand::PatchNodeData {
        node_id: NodeId::new(id),
        patch_json: patch_json.into(),
        page_id: None,
    }
}

fn delete(id: &str) -> EditorCommand {
    EditorCommand::DeleteNode {
        node_id: NodeId::new(id),
        page_id: None,
    }
}

/// Commands that keep the known ids, commands that drop them, and refused
/// ones, mixed: id changes, colliding ids, high counters freed again.
fn program() -> Vec<EditorCommand> {
    vec![
        authored("n500", ""),
        insert("n500"),
        authored("n500", ""),
        patch("n500", r#"{"name":"Renamed"}"#),
        patch("n500-child", r#"{"id":"n900"}"#),
        insert(""),
        delete("n900"),
        insert(""),
        authored("n700", "n500"),
        EditorCommand::MoveNode {
            node_id: NodeId::new("n700"),
            target_parent: NodeId::NONE,
            page_id: None,
            index: Some(0),
        },
        patch("n700", r#"{"type":"rectangle"}"#),
        authored("n700-child", ""),
        insert(""),
        delete("missing"),
        EditorCommand::CopyNode {
            node_id: NodeId::new("n500"),
            target_parent: NodeId::NONE,
            overrides_json: None,
            page_id: None,
        },
        delete("n500"),
        insert(""),
        EditorCommand::SetNodeName {
            node_id: NodeId::new("n700"),
            name: "Last".into(),
        },
    ]
}

#[test]
fn a_run_lands_the_same_document_and_ids_as_single_commands() {
    let mut single = sample();
    let mut run = sample();
    run.begin_write_run();
    for (step, cmd) in program().into_iter().enumerate() {
        let probe = || {
            vec![frame(
                "a",
                "A",
                0.0,
                0.0,
                1.0,
                1.0,
                vec![rect("b", "B", 0.0, 0.0, 1.0, 1.0)],
            )]
        };
        for floor in [0, 5_000] {
            assert_eq!(
                run.assign_fresh_ids(&mut probe(), floor),
                single.assign_fresh_ids(&mut probe(), floor),
                "fresh ids before step {step}"
            );
        }
        assert_eq!(single.apply(cmd.clone()), run.apply(cmd), "step {step}");
        assert_eq!(single.doc, run.doc, "step {step}");
        let known = run.known_ids().expect("open run").clone();
        assert_eq!(known.taken, single.collect_node_ids(), "step {step}");
        assert_eq!(known.max, single.max_node_id(), "step {step}");
    }
}

#[test]
fn a_batch_is_one_undo_step_and_closes_its_run() {
    let mut state = sample();
    let before = state.doc.clone();
    // A full history: steps recorded inside the batch used to push the
    // oldest ones out for good.
    for i in 0..crate::history::HISTORY_CAP {
        state.commit_history();
        state.selection.set.clear();
        state.doc.name = Some(format!("Edit {i}"));
    }
    let oldest = state.history.past.front().expect("full").revision;
    let commands = (0..20)
        .map(|i| authored(&format!("n{}", 100 + i), ""))
        .collect();
    assert!(state.apply(EditorCommand::Batch { commands }));
    assert!(!state.in_write_run());
    assert_eq!(state.history.past.len(), crate::history::HISTORY_CAP);
    assert!(state.history.past.front().expect("full").revision > oldest);
    assert!(find_node(state.active_children(), &NodeId::new("n119")).is_some());
    assert!(state.undo());
    assert_eq!(
        state.doc.children, before.children,
        "one undo takes it all back"
    );

    // A refused batch closes it too.
    let commands = vec![authored("n100", ""), delete("missing")];
    assert!(!state.apply(EditorCommand::Batch { commands }));
    assert!(!state.in_write_run());
    assert_eq!(state.doc.children, before.children);
}

#[test]
fn a_batch_inside_a_run_leaves_the_run_open_with_right_ids() {
    let mut state = sample();
    state.begin_write_run();
    assert!(state.apply(authored("n300", "")));
    let commands = vec![authored("n400", ""), delete("n400")];
    assert!(state.apply(EditorCommand::Batch { commands }));
    assert!(state.in_write_run());
    assert!(state.apply(insert("")));
    let minted = state.active_children().last().expect("inserted");
    assert_eq!(minted.id_str(), "n301");
}

#[test]
fn a_first_undo_step_shares_with_the_hinted_document() {
    let mut state = sample();
    let hint = crate::history_snapshot::SharedDoc::capture(&state.doc, None);
    let shared = hint.root_children()[0].clone();
    assert!(state.with_history_sharing(Some(hint), |state| state.apply(authored("n300", ""))));
    let step = state.history.past.back().expect("one step");
    assert!(std::sync::Arc::ptr_eq(
        &step.doc.root_children()[0],
        &shared
    ));
    assert!(state.history.sharing_hint.is_none());
}

/// A plain insert skips the collection of every id; it must mint what an
/// allocator that checks them mints, odd ids in the document included.
#[test]
fn a_plain_insert_mints_the_ids_a_checked_one_mints() {
    use crate::id_allocator::{DocumentIdAllocator, IdAllocator};
    let mut state = sample();
    for id in ["n0042", "n41", "nope", "N99", "n18446744073709551616"] {
        assert!(state.apply(authored(id, "")));
    }
    let subtree = EditorCommand::InsertSubtree {
        nodes: vec![frame(
            "n41",
            "Copy",
            0.0,
            0.0,
            1.0,
            1.0,
            vec![rect("n41", "Twin", 0.0, 0.0, 1.0, 1.0)],
        )],
        parent_id: NodeId::NONE,
        page_id: None,
    };
    for cmd in [insert(""), subtree, insert("nope")] {
        let mut checked = state.clone();
        let mut allocator =
            DocumentIdAllocator::sequential_for_document(&checked.doc).expect("counter");
        assert!(!allocator.is_above_document());
        assert!(checked
            .apply_with_allocator(cmd.clone(), &mut allocator)
            .expect("ids"));
        assert!(state.apply(cmd));
        assert_eq!(state.doc, checked.doc);
    }
}
