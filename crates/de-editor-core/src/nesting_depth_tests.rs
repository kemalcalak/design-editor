//! The nesting limit on every way a node tree grows (#464).

use super::*;

fn node(json: serde_json::Value) -> PenNode {
    serde_json::from_value(json).expect("test node")
}

/// A chain of `depth` frames `f1` (outermost) … `f<depth>`.
fn chain(prefix: &str, depth: usize) -> PenNode {
    let frame = |level: usize| {
        node(serde_json::json!({
            "type": "frame", "id": format!("{prefix}{level}"),
            "width": 100, "height": 100, "children": []
        }))
    };
    let mut inner = frame(depth);
    for level in (1..depth).rev() {
        let mut outer = frame(level);
        *outer.children_mut_or_insert().expect("container") = vec![inner];
        inner = outer;
    }
    inner
}

fn state(roots: Vec<PenNode>) -> EditorState {
    let mut state = EditorState::new();
    state.doc.children = roots;
    state
}

fn insert(nodes: Vec<PenNode>, parent: &str) -> EditorCommand {
    EditorCommand::InsertSubtree {
        nodes,
        parent_id: NodeId::new(parent),
        page_id: None,
    }
}

fn move_into(id: &str, parent: &str) -> EditorCommand {
    EditorCommand::MoveNode {
        node_id: NodeId::new(id),
        target_parent: NodeId::new(parent),
        page_id: None,
        index: None,
    }
}

/// A debug build clones a node in ~72 KiB of stack, so the trees at the
/// limit need the stack document threads get.
fn on_document_stack(test: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(DOCUMENT_STACK_BYTES)
        .spawn(test)
        .expect("spawn")
        .join()
        .expect("fits the document stack");
}

fn assert_refused(state: &mut EditorState, cmd: EditorCommand) {
    let before = state.doc.clone();
    let revision = state.revision;
    let undo = state.history.past.len();
    assert_eq!(state.nesting_refusal(&cmd), Some(NestingDepthError));
    assert!(!state.apply(cmd), "too deep");
    assert_eq!(state.doc, before, "a refused write changes nothing");
    assert_eq!(state.revision, revision);
    assert_eq!(state.history.past.len(), undo);
}

#[test]
fn depth_counts_pages_and_instance_owned_nodes() {
    assert_eq!(forest_depth(&[]), 0);
    assert_eq!(forest_depth(&[chain("a", 3), chain("b", 5)]), 5);
    let instance = node(serde_json::json!({
        "type": "ref", "id": "i", "ref": "m",
        "descendants": {"slot": {"type": "frame", "id": "s", "children": [
            {"type": "frame", "id": "t", "children": []}
        ]}}
    }));
    assert!(forest_depth(&[instance]) >= 3);
}

#[test]
fn an_insert_fills_the_document_up_to_the_limit_and_no_further() {
    on_document_stack(|| {
        let mut state = state(vec![chain("f", MAX_NODE_DEPTH - 1)]);
        let deepest = format!("f{}", MAX_NODE_DEPTH - 1);
        assert_refused(&mut state, insert(vec![chain("x", 2)], &deepest));
        assert!(state.apply(insert(vec![chain("x", 1)], &deepest)));
        assert_eq!(document_depth(&state.doc), MAX_NODE_DEPTH);
        // An edit that adds no level still lands on a full document.
        assert!(state.apply(insert(vec![chain("y", 1)], "f1")));
    });
}

#[test]
fn nesting_again_and_again_stops_at_the_limit() {
    on_document_stack(|| {
        let mut state = state(vec![chain("f", 1)]);
        let mut parent = "f1".to_string();
        let mut applied = 1;
        for _ in 0..2 * MAX_NODE_DEPTH {
            let known = state.collect_node_ids();
            let cmd = EditorCommand::InsertNode {
                kind: "frame".into(),
                name: "Nested".into(),
                x: 0,
                y: 0,
                width: 10,
                height: 10,
                fill_hex: None,
                target_parent: NodeId::new(&parent),
                page_id: None,
            };
            if !state.apply(cmd) {
                break;
            }
            applied += 1;
            let added = state.collect_node_ids();
            parent = added
                .difference(&known)
                .next()
                .expect("the new node")
                .as_str()
                .to_string();
        }
        assert_eq!(applied, MAX_NODE_DEPTH);
        assert_eq!(document_depth(&state.doc), MAX_NODE_DEPTH);
    });
}

#[test]
fn moves_copies_patches_and_batches_are_checked_too() {
    on_document_stack(|| {
        let half = MAX_NODE_DEPTH / 2 + 1;
        let mut state = state(vec![chain("a", half), chain("b", half)]);
        let deepest = format!("a{half}");
        assert_refused(&mut state, move_into("b1", &deepest));
        assert_refused(
            &mut state,
            EditorCommand::CopyNode {
                node_id: NodeId::new("b1"),
                target_parent: NodeId::new(&deepest),
                overrides_json: None,
                page_id: None,
            },
        );
        let children = serde_json::to_string(&[chain("p", 30)]).expect("json");
        let patch = |id: &str| EditorCommand::PatchNodeData {
            node_id: NodeId::new(id),
            patch_json: format!(r#"{{"children":{children}}}"#),
            page_id: None,
        };
        assert!(state.apply(patch("b1")));
        assert!(state.apply(insert(
            vec![chain("q", MAX_NODE_DEPTH - half - 10)],
            &deepest
        )));
        let last = format!("a{half}");
        assert!(state.nesting_refusal(&patch(&last)).is_none());
        // The second command of the program is the one that goes too deep.
        assert_refused(
            &mut state,
            EditorCommand::Batch {
                commands: vec![insert(vec![chain("r", 1)], "b1"), move_into("a1", "p30")],
            },
        );
    });
}

#[test]
fn other_refusals_are_not_blamed_on_the_depth() {
    let state = state(vec![chain("f", 2)]);
    assert_eq!(state.nesting_refusal(&move_into("nope", "f1")), None);
}

#[test]
fn canvas_edits_stop_at_the_limit() {
    on_document_stack(|| {
        let mut state = state(vec![chain("f", MAX_NODE_DEPTH), chain("g", 1)]);
        let deepest = NodeId::new(format!("f{MAX_NODE_DEPTH}"));
        let g = NodeId::new("g1");
        assert!(!state.reorder_into(g.clone(), deepest.clone()));
        assert!(state.reorder_before(g.clone(), deepest.clone()));
        assert!(!state.reorder_after(NodeId::new("f1"), g.clone()));

        state.set_single_selection(NodeId::new("f1"));
        let mut next_id = 1;
        assert_eq!(state.group_selected(&mut next_id), None);

        // Copied outer frame pasted into the deepest one.
        state.copy_selected();
        state.set_single_selection(deepest);
        let before = state.doc.clone();
        assert!(state.paste_clipboard(&mut next_id, 10.0).is_empty());
        assert_eq!(state.doc, before);
        assert!(state
            .insert_subtree_returning_root_ids(vec![chain("z", 1)], &g)
            .is_none());
    });
}

#[test]
fn an_svg_nested_past_the_limit_imports_nothing() {
    let svg = |depth: usize| {
        format!(
            r#"<svg viewBox="0 0 10 10">{}<rect width="4" height="4"/><rect width="5" height="5"/>{}</svg>"#,
            "<g>".repeat(depth),
            "</g>".repeat(depth)
        )
    };
    let mut state = EditorState::new();
    let mut next_id = 1;
    assert_eq!(
        state.import_svg(&mut next_id, &svg(MAX_NODE_DEPTH + 5), (0.0, 0.0)),
        0
    );
    assert!(state.doc.children.is_empty());
    assert_eq!(state.import_svg(&mut next_id, &svg(20), (0.0, 0.0)), 1);
}

/// What the check adds to a write. Run with `cargo test -p de-editor-core
/// --release depth_check_cost -- --ignored --nocapture`.
#[test]
#[ignore = "timing probe; run in release"]
fn depth_check_cost_on_a_large_document() {
    let roots = (0..2_000).map(|i| chain(&format!("c{i}-"), 10)).collect();
    let state = state(roots);
    let started = std::time::Instant::now();
    for _ in 0..100 {
        std::hint::black_box(document_depth(&state.doc));
    }
    println!("20,000 nodes: {:?} per check", started.elapsed() / 100);
}
