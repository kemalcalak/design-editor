//! The nesting limit on every way a node tree grows (#464).

use super::*;
use crate::walkers;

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
    assert_eq!(state.nesting_refusal(&cmd), Some(NestingRefusal::Nodes));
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

fn frame_with(id: &str, children: Vec<PenNode>) -> PenNode {
    let mut frame = chain(id, 1);
    *frame.children_mut_or_insert().expect("container") = children;
    frame
}

/// Nothing is remembered between writes, so a document that changed some
/// other way is judged as it is now.
#[test]
fn a_write_is_judged_by_the_tree_as_it_is_now() {
    on_document_stack(|| {
        let mut state = state(vec![chain("f", 2)]);
        let grow = |state: &mut EditorState| state.apply(insert(vec![chain("x", 10)], "f2"));
        assert!(grow(&mut state));

        // Written directly, past every mutator.
        state.doc.children = vec![frame_with("top", vec![chain("f", 2)])];
        *state.doc.children[0].children_mut().expect("children") = chain("d", MAX_NODE_DEPTH - 3)
            .children()
            .cloned()
            .map(|mut inner| {
                inner.push(chain("side", 1));
                inner
            })
            .expect("chain");
        let deepest = format!("d{}", MAX_NODE_DEPTH - 3);
        assert_refused(&mut state, insert(vec![chain("x", 4)], &deepest));

        // Undo makes room again, redo takes it.
        let shallow = state.doc.clone();
        state.commit_history();
        assert!(state.apply(insert(vec![chain("x", 3)], &deepest)));
        let last = state.doc.clone();
        assert!(state.undo());
        assert_eq!(state.doc, shallow);
        assert!(state
            .nesting_refusal(&insert(vec![chain("y", 3)], &deepest))
            .is_none());
        assert!(state.redo());
        assert_eq!(state.doc, last);

        // A replaced document.
        let mut full = EditorState::new().doc;
        full.children = vec![chain("f", MAX_NODE_DEPTH)];
        state.replace_document(full);
        assert_refused(
            &mut state,
            insert(vec![chain("x", 1)], &format!("f{MAX_NODE_DEPTH}")),
        );
        let mut small = EditorState::new().doc;
        small.children = vec![chain("f", 2)];
        state.replace_document(small);
        assert!(grow(&mut state));
    });
}

#[test]
fn the_page_a_command_names_is_the_one_measured() {
    on_document_stack(|| {
        let mut state = state(vec![chain("f", MAX_NODE_DEPTH)]);
        assert!(state.add_page().is_some());
        let pages = state.doc.pages.as_mut().expect("pages");
        pages[0].children = vec![chain("f", MAX_NODE_DEPTH)];
        pages[1].children = vec![chain("g", 1)];
        let deep_page = pages[0].id.clone();
        let deepest = format!("f{MAX_NODE_DEPTH}");
        state.set_active_page(1);
        let EditorCommand::InsertSubtree {
            nodes, parent_id, ..
        } = insert(vec![chain("x", 1)], &deepest)
        else {
            unreachable!()
        };
        assert_refused(
            &mut state,
            EditorCommand::InsertSubtree {
                nodes,
                parent_id,
                page_id: Some(deep_page),
            },
        );
    });
}

#[test]
fn plain_fields_never_count_as_nodes() {
    on_document_stack(|| {
        let mut state = state(vec![chain("f", MAX_NODE_DEPTH)]);
        let deepest = NodeId::new(format!("f{MAX_NODE_DEPTH}"));
        let patch = |json: &str| EditorCommand::PatchNodeData {
            node_id: deepest.clone(),
            patch_json: json.to_string(),
            page_id: None,
        };
        let fill = r##"[{"type":"linear_gradient","stops":[{"offset":0,"color":"#ffffff"}]}]"##;
        assert!(state.apply(patch(&format!(r#"{{"fill":{fill}}}"#))));
        // An empty list beside deep fields: the bound says maybe, the node no.
        assert!(state.apply(patch(&format!(r#"{{"fill":{fill},"children":[]}}"#))));
        let child = r#"[{"type":"frame","id":"in"}]"#;
        assert_refused(&mut state, patch(&format!(r#"{{"children":{child}}}"#)));
        assert_refused(
            &mut state,
            patch(&format!(r#"{{"\u0063hildren":{child}}}"#)),
        );
    });
}

/// Component writes build their nodes themselves; each checks them where
/// they land.
#[test]
fn component_writes_stop_at_the_limit() {
    use crate::instance_command::InstanceCommand;
    use crate::instance_edit::InstanceEdit;
    on_document_stack(|| {
        let instance = |id: &str| node(serde_json::json!({"type": "ref", "id": id, "ref": "m1"}));
        let mut master = chain("m", 3);
        if let PenNode::Frame(frame) = &mut master {
            frame.reusable = Some(true);
        }
        let mut host = chain("f", MAX_NODE_DEPTH - 1);
        let deepest = NodeId::new(format!("f{}", MAX_NODE_DEPTH - 1));
        walkers::find_node_mut(std::slice::from_mut(&mut host), &deepest)
            .and_then(PenNodeExt::children_mut_or_insert)
            .expect("deepest")
            .push(instance("i"));
        let mut state = EditorState::from_document({
            let mut doc = EditorState::new().doc;
            doc.children = vec![host, master, instance("j")];
            doc
        });
        let edit = |instance: &str, edit: InstanceEdit| EditorCommand::EditInstanceDescendant {
            instance_id: NodeId::new(instance),
            path: "m2".into(),
            edit,
            page_id: None,
        };
        let slot = || InstanceEdit::InsertChildren {
            nodes: vec![chain("own", 1)],
            index: None,
        };
        let detach = |instance: &str| {
            EditorCommand::Instance(Box::new(InstanceCommand::Detach {
                node_id: NodeId::new(instance),
                page_id: None,
            }))
        };
        let before = state.doc.clone();
        for refused in [edit("i", slot()), detach("i")] {
            assert!(!state.apply(refused));
            assert_eq!(state.doc, before);
        }
        // Styling the same instance adds no level, and higher up all fit.
        let style = InstanceEdit::Patch {
            patch_json: r##"{"fill":[{"type":"solid","color":"#112233"}]}"##.into(),
        };
        assert!(state.apply(edit("i", style)));
        assert!(state.apply(edit("j", slot())));
        assert!(state.apply(detach("j")));
    });
}

#[test]
fn an_svg_below_a_deep_parent_is_refused_whole() {
    on_document_stack(|| {
        let mut state = state(vec![chain("f", MAX_NODE_DEPTH - 1)]);
        let import = |parent: usize| EditorCommand::ImportSvg {
            svg: r#"<svg viewBox="0 0 9 9"><rect width="4" height="4"/></svg>"#.into(),
            x: 0,
            y: 0,
            target_parent: NodeId::new(format!("f{parent}")),
            page_id: None,
        };
        let before = state.doc.clone();
        let undo = state.history.past.len();
        assert!(!state.apply(import(MAX_NODE_DEPTH - 1)));
        assert_eq!(state.doc, before);
        assert_eq!(state.history.past.len(), undo);
        assert!(state.apply(import(MAX_NODE_DEPTH - 2)));
    });
}
