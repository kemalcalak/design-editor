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
        assert_eq!(run.known_max(), Some(single.max_node_id()), "step {step}");
        let used = single.collect_node_ids();
        for id in ["n500", "n500-child", "n700", "n900", "n901", "a", "n0500"] {
            // Asked twice: the second answer comes from the collected ids.
            for _ in 0..2 {
                assert_eq!(
                    run.ids_are_free(&HashSet::from([id]), None),
                    !used.contains(&NodeId::new(id)),
                    "{id} after step {step}"
                );
                assert_eq!(
                    single.ids_are_free(&HashSet::from([id]), None),
                    !used.contains(&NodeId::new(id)),
                    "{id} after step {step}"
                );
            }
            assert!(run.ids_are_free(&HashSet::from([id]), Some(&NodeId::new(id))));
        }
        let taken = run.write_run.as_ref().and_then(|run| run.taken.as_ref());
        assert_eq!(taken, Some(&used), "step {step}");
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

/// Random programs over a document that repeats an id on two pages and
/// inside one: a remembered parent must always be the node a search finds.
#[test]
fn random_programs_find_the_parents_a_search_finds() {
    let mut start = sample();
    let twin = |id: &str| {
        let inner = frame("twin", "Inner", 0.0, 0.0, 5.0, 5.0, vec![]);
        frame(id, "Holder", 0.0, 0.0, 9.0, 9.0, vec![inner])
    };
    start
        .active_children_mut()
        .extend([twin("h1"), twin("h2"), twin("h3")]);
    assert!(start.apply(EditorCommand::AddPage {
        name: None,
        children: Some(vec![twin("h1"), twin("other")]),
    }));
    let page_ids: Vec<String> = start
        .doc
        .pages
        .iter()
        .flatten()
        .map(|page| page.id.clone())
        .collect();
    for seed in 1..=12u64 {
        let mut random = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut pick = |count: usize| {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            (random % count as u64) as usize
        };
        let mut single = start.clone();
        let mut run = start.clone();
        run.begin_write_run();
        let mut names: Vec<String> = ["twin", "h1", "h2", "h3", "other", "missing"]
            .map(String::from)
            .to_vec();
        let mut parent = names[0].clone();
        for step in 0..150 {
            // Programs stay with one parent for a while.
            if pick(4) == 0 {
                parent = names[pick(names.len())].clone();
            }
            let page_id = [None, Some(page_ids[pick(page_ids.len())].clone())][pick(2)].clone();
            let cmd = match pick(12) {
                0 => delete(&parent),
                1 => EditorCommand::MoveNode {
                    node_id: NodeId::new(names[pick(names.len())].as_str()),
                    target_parent: NodeId::NONE,
                    page_id,
                    index: Some(0),
                },
                2 => patch(&parent, r#"{"name":"Patched"}"#),
                3 => patch(&names[pick(names.len())], r#"{"id":"twin"}"#),
                4 => EditorCommand::SetActivePage {
                    index: pick(page_ids.len()) as u32,
                },
                _ => {
                    let id = format!("n{}", 1_000 + step);
                    names.push(id.clone());
                    EditorCommand::InsertAuthoredSubtreePreservingRoots {
                        nodes: vec![twin(&id)]
                            .into_iter()
                            .map(|mut node| {
                                let inner = &mut node.children_mut().expect("inner")[0];
                                inner.base_mut().id = format!("{id}-in");
                                node
                            })
                            .collect(),
                        parent_id: NodeId::new_opt(parent.as_str()).unwrap_or(NodeId::NONE),
                        page_id,
                    }
                }
            };
            assert_eq!(
                single.apply(cmd.clone()),
                run.apply(cmd.clone()),
                "seed {seed} step {step}: {cmd:?}"
            );
            assert_eq!(single.doc, run.doc, "seed {seed} step {step}: {cmd:?}");
        }
    }
}

/// The remembered parent stands at the level a search finds, so the nesting
/// limit (#464) refuses the same inserts, also after the parent moved.
#[test]
fn a_remembered_parent_keeps_the_nesting_limit() {
    // Copying a document this deep needs the stack its threads have.
    std::thread::Builder::new()
        .stack_size(crate::nesting_depth::DOCUMENT_STACK_BYTES)
        .spawn(inserts_around_the_nesting_limit)
        .expect("thread")
        .join()
        .expect("no panic");
}

fn inserts_around_the_nesting_limit() {
    use crate::nesting_depth::{document_depth, MAX_NODE_DEPTH};
    let chain = |id: &str, levels: usize| {
        (0..levels).fold(None, |inner, level| {
            let children = Vec::from_iter(inner);
            let id = format!("{id}-{level}");
            Some(frame(&id, "Level", 0.0, 0.0, 9.0, 9.0, children))
        })
    };
    let add =
        |id: &str, levels, parent: &str| EditorCommand::InsertAuthoredSubtreePreservingRoots {
            nodes: Vec::from_iter(chain(id, levels)),
            parent_id: NodeId::new_opt(parent).unwrap_or(NodeId::NONE),
            page_id: None,
        };
    let mut single = sample();
    let mut run = sample();
    run.begin_write_run();
    let program = [
        (add("deep", MAX_NODE_DEPTH - 1, ""), true),
        (add("a", 1, "deep-0"), true),
        (add("b", 2, "deep-0"), false),
        (add("c", 1, "deep-0"), true),
        (add("d", 1, "a-0"), false),
        (add("e", 3, "deep-2"), true),
        (add("f", 4, "deep-2"), false),
        (add("g", MAX_NODE_DEPTH + 1, ""), false),
        (
            EditorCommand::MoveNode {
                node_id: NodeId::new("deep-2"),
                target_parent: NodeId::NONE,
                page_id: None,
                index: None,
            },
            true,
        ),
        (add("h", 4, "deep-2"), true),
        (add("i", MAX_NODE_DEPTH, "deep-2"), false),
    ];
    for (step, (cmd, lands)) in program.into_iter().enumerate() {
        assert_eq!(single.apply(cmd.clone()), lands, "step {step}");
        assert_eq!(run.apply(cmd), lands, "step {step}");
        assert_eq!(single.doc, run.doc, "step {step}");
        assert!(document_depth(&run.doc) <= MAX_NODE_DEPTH, "step {step}");
    }
}
