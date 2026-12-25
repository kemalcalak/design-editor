//! What instances show against the nesting limit (#511).

use super::*;
use crate::components::ComponentLibrary;
use crate::instance_command::InstanceCommand;
use crate::ref_resolve::resolve_refs_for_canvas_roots;
use crate::EditorCommand;

fn node(json: serde_json::Value) -> PenNode {
    serde_json::from_value(json).expect("test node")
}

/// A master `id` of `height` frames (`id`, `id-2`, …) around `content`.
fn master(id: &str, height: usize, content: Vec<PenNode>) -> PenNode {
    let mut children = content;
    for level in (1..=height).rev() {
        let id = match level {
            1 => id.to_string(),
            _ => format!("{id}-{level}"),
        };
        let mut frame = node(serde_json::json!({
            "type": "frame", "id": id, "width": 9, "height": 9
        }));
        *frame.children_mut_or_insert().expect("container") = children;
        children = vec![frame];
    }
    let mut root = children.remove(0);
    if let PenNode::Frame(frame) = &mut root {
        frame.reusable = Some(true);
    }
    root
}

fn instance(id: &str, of: &str) -> PenNode {
    node(serde_json::json!({"type": "ref", "id": id, "ref": of}))
}

fn state(roots: Vec<PenNode>) -> EditorState {
    let mut doc = EditorState::new().doc;
    doc.children = roots;
    EditorState::from_document(doc)
}

fn insert_instance(of: &str, parent: &str) -> EditorCommand {
    EditorCommand::Instance(Box::new(InstanceCommand::Insert {
        component_id: NodeId::new(of),
        parent: NodeId::new(parent),
        x: None,
        y: None,
        descendants_json: None,
        page_id: None,
    }))
}

fn insert_nodes(nodes: Vec<PenNode>, parent: &str) -> EditorCommand {
    EditorCommand::InsertAuthoredSubtree {
        nodes,
        parent_id: NodeId::new(parent),
        page_id: None,
    }
}

fn on_document_stack(test: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(DOCUMENT_STACK_BYTES)
        .spawn(test)
        .expect("spawn")
        .join()
        .expect("fits the document stack");
}

fn assert_refused(state: &mut EditorState, cmd: EditorCommand) {
    let (before, revision, undo) = (state.doc.clone(), state.revision, state.history.past.len());
    let what = format!("{cmd:?}");
    assert!(!state.apply(cmd), "{what}");
    assert_eq!(
        state.nesting_refusal(),
        Some(NestingRefusal::Instances),
        "{what}"
    );
    assert_eq!(state.doc, before, "a refused write changes nothing");
    assert_eq!((state.revision, state.history.past.len()), (revision, undo));
}

/// The deepest level the canvas draws, everything expanded.
fn drawn_depth(state: &EditorState) -> usize {
    forest_depth(&resolve_refs_for_canvas_roots(
        &state.doc.children,
        &state.doc,
    ))
}

/// Masters of 50 levels: two inside each other fit, three do not.
fn three_masters() -> EditorState {
    state(vec![
        master("a", 50, vec![]),
        master("b", 50, vec![]),
        master("c", 50, vec![]),
    ])
}

#[test]
fn a_chain_built_from_the_inside_out_stops_at_the_limit() {
    on_document_stack(|| {
        let mut state = three_masters();
        assert!(state.apply(insert_instance("c", "b-50")));
        assert_eq!(drawn_depth(&state), 100);
        // `a` would show 150 levels. 28 levels down there is room for 100.
        assert_refused(&mut state, insert_instance("b", "a-50"));
        assert_refused(&mut state, insert_instance("b", "a-29"));
        assert!(state.apply(insert_instance("b", "a-28")));
        assert_eq!(drawn_depth(&state), MAX_NODE_DEPTH);
        assert!(cut_instances(&state.doc).is_empty(), "all of it is drawn");
    });
}

#[test]
fn a_chain_built_from_the_outside_in_stops_at_the_limit() {
    on_document_stack(|| {
        let mut state = three_masters();
        assert!(state.apply(insert_instance("b", "a-50")));
        // `b` alone has room for `c`; inside `a` it has not.
        assert_refused(&mut state, insert_instance("c", "b-50"));
        assert_refused(&mut state, insert_nodes(vec![instance("n", "c")], "b-29"));
        assert!(state.apply(insert_nodes(vec![instance("n", "c")], "b-28")));
        assert_eq!(drawn_depth(&state), MAX_NODE_DEPTH);
        // Plain nodes in a component are never refused for its instances.
        assert!(state.apply(insert_nodes(vec![master("plain", 9, vec![])], "c-50")));
        assert_eq!(cut_instances(&state.doc).len(), 1);
    });
}

#[test]
fn every_write_that_places_an_instance_is_checked() {
    on_document_stack(|| {
        let mut state = state(vec![
            master("deep", 100, vec![instance("i", "small")]),
            master("small", 1, vec![]),
            master("tall", 50, vec![]),
            instance("loose", "tall"),
        ]);
        let parent = || NodeId::new("deep-100");
        let page_id = None;
        let refused = [
            insert_instance("tall", "deep-100"),
            insert_nodes(vec![instance("n", "tall")], "deep-100"),
            EditorCommand::InsertSubtree {
                nodes: vec![instance("n", "tall")],
                parent_id: parent(),
                page_id: page_id.clone(),
            },
            EditorCommand::MoveNode {
                node_id: NodeId::new("loose"),
                target_parent: parent(),
                page_id: page_id.clone(),
                index: None,
            },
            EditorCommand::CopyNode {
                node_id: NodeId::new("loose"),
                target_parent: parent(),
                overrides_json: None,
                page_id: page_id.clone(),
            },
            EditorCommand::PatchNodeData {
                node_id: parent(),
                patch_json: r#"{"children":[{"type":"ref","id":"n","ref":"tall"}]}"#.into(),
                page_id: page_id.clone(),
            },
            EditorCommand::ReplaceSubtree {
                node_id: NodeId::new("i"),
                node: Box::new(instance("n", "tall")),
                drop_children: true,
                page_id: page_id.clone(),
            },
            EditorCommand::AddPage {
                name: None,
                children: Some(vec![master("page", 100, vec![instance("n", "tall")])]),
            },
            EditorCommand::Instance(Box::new(InstanceCommand::Swap {
                node_id: NodeId::new("i"),
                component_id: NodeId::new("tall"),
                page_id,
            })),
        ];
        for cmd in refused {
            assert_refused(&mut state, cmd);
        }
        // The panel's swap and a paste go past the commands.
        let before = state.doc.clone();
        assert!(!state.set_instance_component(&NodeId::new("i"), &NodeId::new("tall")));
        assert_eq!(
            state.nesting_refused.take(),
            Some(NestingRefusal::Instances)
        );
        state.set_single_selection(NodeId::new("loose"));
        state.copy_selected();
        state.set_single_selection(parent());
        assert!(state.paste_clipboard(&mut 1, 10.0).is_empty());
        assert_eq!(
            state.nesting_refused.take(),
            Some(NestingRefusal::Instances)
        );
        assert_eq!(state.doc, before);
    });
}

/// A document from before the check opens cut, and stays editable: the way
/// out is moving things to where they fit.
#[test]
fn an_instance_that_is_already_cut_can_be_moved() {
    on_document_stack(|| {
        let mut state = state(vec![
            master("a", 50, vec![instance("ib", "b")]),
            master("b", 50, vec![instance("ic", "c")]),
            master(
                "c",
                50,
                vec![node(serde_json::json!({"type": "frame", "id": "last"}))],
            ),
            master("board", 90, vec![]),
        ]);
        assert_eq!(drawn_depth(&state), MAX_NODE_DEPTH);
        // `ic` is whole on its own; `ib` shows 151 levels.
        assert_eq!(cut_instances(&state.doc), ["ib"]);
        assert!(state.reorder_into(NodeId::new("ib"), NodeId::new("board-90")));
        assert!(state.reorder_into(NodeId::new("ib"), NodeId::new("a-2")));
        // Whole ones are still kept from being cut.
        assert!(!state.reorder_into(NodeId::new("ic"), NodeId::new("board-90")));
        assert_eq!(
            state.nesting_refused.take(),
            Some(NestingRefusal::Instances)
        );
    });
}

/// Cut and paste is a move as well.
#[test]
fn an_instance_that_is_already_cut_can_be_cut_and_pasted() {
    on_document_stack(|| {
        let mut state = state(vec![
            master("a", 50, vec![instance("ib", "b")]),
            master("b", 50, vec![instance("ic", "c")]),
            master("c", 50, vec![]),
            master("board", 90, vec![instance("ideep", "c")]),
            instance("ia", "a"),
            instance("whole", "c"),
        ]);
        let before = state.doc.clone();
        let mut cut_and_paste = |id: &str, into: &str| {
            state.doc = before.clone();
            state.set_single_selection(NodeId::new(id));
            assert!(state.apply(EditorCommand::CutSelected));
            state.set_single_selection(NodeId::new(into));
            state.apply(EditorCommand::PasteClipboard { offset_px: 10 })
        };
        // Too deep on its own, and too deep only where it stood.
        assert!(cut_and_paste("ia", "nowhere"));
        assert!(cut_and_paste("ideep", "board-90"));
        // One that was drawn whole is still kept from being cut.
        assert!(!cut_and_paste("whole", "board-90"));
        assert_eq!(state.nesting_refusal(), Some(NestingRefusal::Instances));
    });
}

/// The instances a component set write leaves too deep count wherever they
/// are: the switched one, or one that shows another variant from then on.
#[test]
fn a_variant_that_does_not_fit_is_refused() {
    use crate::component_set::{ComponentSetCommand, VariantError};
    on_document_stack(|| {
        let mut set = node(serde_json::json!({
            "type": "frame", "id": "set", "componentSet": {"axes": {"size": ["sm", "lg"]}}
        }));
        let variant = |id: &str, height, size: &str| {
            let mut master = master(id, height, vec![]);
            if let PenNode::Frame(frame) = &mut master {
                frame.variant_values = Some([("size".to_string(), size.to_string())].into());
            }
            master
        };
        *set.children_mut_or_insert().expect("frame") =
            vec![variant("sm", 2, "sm"), variant("lg", 60, "lg")];
        let small = node(serde_json::json!({
            "type": "ref", "id": "i", "ref": "sm", "variant": {"size": "sm"}
        }));
        let mut state = state(vec![set, master("board", 100, vec![small])]);
        let before = state.doc.clone();
        let (revision, undo) = (state.revision, state.history.past.len());
        let switch = |id: &str| ComponentSetCommand::SetInstanceVariant {
            node_id: id.into(),
            variant: [("size".to_string(), "lg".to_string())].into(),
        };
        assert_eq!(
            state.apply_component_set(&switch("i")),
            Err(VariantError::TooDeep(NestingRefusal::Instances))
        );
        assert_eq!(state.doc, before);
        assert_eq!((state.revision, state.history.past.len()), (revision, undo));

        // Where there is room it switches.
        let loose = node(serde_json::json!({
            "type": "ref", "id": "loose", "ref": "sm", "variant": {"size": "sm"}
        }));
        state.doc.children.push(loose);
        assert!(state.apply_component_set(&switch("loose")).is_ok());

        // Dropping the small variant would leave `i` with the tall one.
        let removed = state.apply_component_set(&ComponentSetCommand::RemoveValue {
            set_id: "set".into(),
            axis: "size".into(),
            value: "sm".into(),
        });
        assert_eq!(
            removed,
            Err(VariantError::TooDeep(NestingRefusal::Instances))
        );
    });
}

/// An insert at the page root that takes the place of the empty starter frame
/// brings instances like any other.
#[test]
fn a_replaced_starter_frame_leaves_a_run_nothing_stale() {
    on_document_stack(|| {
        let starter =
            || crate::test_support::frame("root-frame", "Frame", 0.0, 0.0, 9.0, 9.0, vec![]);
        let deep = || {
            let mut root = master("deep", 80, vec![instance("im", "m")]);
            if let PenNode::Frame(frame) = &mut root {
                frame.reusable = None;
            }
            root
        };
        let roots = || {
            vec![
                starter(),
                master("m", 30, vec![]),
                master("tall", 40, vec![]),
                master("small", 2, vec![]),
            ]
        };
        let commands = || {
            vec![
                insert_nodes(vec![instance("a1", "small")], "m-30"),
                EditorCommand::InsertAuthoredSubtree {
                    nodes: vec![deep()],
                    parent_id: NodeId::NONE,
                    page_id: None,
                },
                insert_nodes(vec![instance("a2", "tall")], "m-30"),
            ]
        };
        let mut single = state(roots());
        let applied: Vec<bool> = commands()
            .into_iter()
            .map(|cmd| single.apply(cmd))
            .collect();
        assert_eq!(applied, [true, true, false]);
        assert_eq!(
            single.doc.children.len(),
            4,
            "the starter frame was replaced"
        );

        let mut run = state(roots());
        run.begin_write_run();
        let applied: Vec<bool> = commands().into_iter().map(|cmd| run.apply(cmd)).collect();
        assert_eq!(applied, [true, true, false]);
        run.end_write_run();
        assert_eq!(run.doc, single.doc);

        let mut batch = state(roots());
        let before = batch.doc.clone();
        assert!(!batch.apply(EditorCommand::Batch {
            commands: commands(),
        }));
        assert!(batch.nesting_refusal().is_some());
        assert_eq!(batch.doc, before);
    });
}

/// What a run keeps about the instances is what a fresh look finds, whatever
/// was inserted, moved, patched or refused on the way.
#[test]
fn a_run_of_writes_judges_every_one_as_a_single_write_would() {
    on_document_stack(|| {
        let roots = || {
            vec![
                master("m", 30, vec![]),
                master("n", 30, vec![]),
                master("tall", 40, vec![]),
                master("small", 2, vec![]),
                master("board", 60, vec![]),
                instance("im", "m"),
            ]
        };
        let patch = |id: &str, json: &str| EditorCommand::PatchNodeData {
            node_id: NodeId::new(id),
            patch_json: json.into(),
            page_id: None,
        };
        let to = |id: &str, parent: &str| EditorCommand::MoveNode {
            node_id: NodeId::new(id),
            target_parent: NodeId::new(parent),
            page_id: None,
            index: None,
        };
        let commands = [
            insert_nodes(vec![instance("a1", "small")], "m-30"),
            insert_nodes(vec![instance("a2", "tall")], "m-30"),
            // Deep below the board, `tall` fits in `m` no longer.
            to("im", "board-60"),
            insert_nodes(vec![instance("a3", "tall")], "m-30"),
            insert_nodes(vec![instance("a4", "small")], "m-30"),
            // Up again it does.
            to("im", "board"),
            insert_nodes(vec![instance("a5", "tall")], "m-30"),
            // A component that arrives with an instance around it.
            insert_nodes(
                vec![master("new", 20, vec![instance("in", "n")])],
                "board-60",
            ),
            insert_nodes(vec![instance("a6", "tall")], "n-30"),
            patch("in", r#"{"opacity":0.5}"#),
            patch("in", r#"{"ref":"small"}"#),
            insert_nodes(vec![instance("a7", "tall")], "n-30"),
            insert_instance("n", "m-30"),
            insert_nodes(vec![instance("a8", "tall")], "n-30"),
            EditorCommand::DeleteNode {
                node_id: NodeId::new("a8"),
                page_id: None,
            },
        ];
        let mut run = state(roots());
        run.begin_write_run();
        let mut single = state(roots());
        let mut refused = 0;
        for cmd in commands {
            let what = format!("{cmd:?}");
            let applied = run.apply(cmd.clone());
            assert_eq!(applied, single.apply(cmd), "{what}");
            assert_eq!(run.nesting_refusal().is_some(), !applied, "{what}");
            assert_eq!(run.doc, single.doc, "{what}");
            refused += usize::from(!applied);
        }
        assert!(refused >= 2, "{refused}");
    });
}

/// The measure and the expansion agree wherever nothing is cut: variants,
/// replaced descendants, slot content and cycles included.
#[test]
fn the_measured_height_is_the_drawn_one() {
    let json = r##"{"version":"1.0.0","children":[
      {"type":"frame","id":"board","children":[
        {"type":"ref","id":"b1","ref":"set","variant":{"size":"lg"}},
        {"type":"ref","id":"b2","ref":"outer"}]},
      {"type":"ref","id":"owned","ref":"outer","descendants":{
        "leaf":{"type":"frame","id":"leaf","children":[
          {"type":"ref","id":"deep","ref":"lg"}]}}},
      {"type":"ref","id":"loop","ref":"cycle"},
      {"type":"ref","id":"gone","ref":"missing"},
      {"type":"frame","id":"outer","reusable":true,"children":[
        {"type":"rectangle","id":"leaf"},
        {"type":"ref","id":"nested","ref":"lg"}]},
      {"type":"frame","id":"cycle","reusable":true,"children":[
        {"type":"ref","id":"again","ref":"cycle"}]},
      {"type":"frame","id":"set","componentSet":{"axes":{"size":["sm","lg"]}},"children":[
        {"type":"frame","id":"sm","reusable":true,"variantValues":{"size":"sm"}},
        {"type":"frame","id":"lg","reusable":true,"variantValues":{"size":"lg"},"children":[
          {"type":"frame","id":"x","children":[{"type":"frame","id":"y"}]}]}]}
    ]}"##;
    let doc = jian_ops_schema::load_str(json).expect("parses").value;
    let components = ComponentLibrary::from_document(&doc);
    let mut checked = 0;
    let plain = node(serde_json::json!({"type": "frame", "id": "plain"}));
    for root in &doc.children {
        let root = std::slice::from_ref(root);
        let drawn = forest_depth(&resolve_refs_for_canvas_roots(root, &doc));
        let fits = |levels: usize| {
            let around = vec![&plain; MAX_NODE_DEPTH - levels];
            shown::fits_expanded(&doc, &components, None, &around, root)
        };
        match root[0].id_str() {
            // An instance that is dropped still takes its authored level.
            "gone" | "cycle" | "loop" => assert!(fits(3)),
            _ if crate::ref_resolve::root_has_refs(&root[0]) => {
                assert!(fits(drawn), "{}", root[0].id_str());
                assert!(!fits(drawn - 1), "{}", root[0].id_str());
                checked += 1;
            }
            _ => {}
        }
    }
    assert_eq!(checked, 3);
    assert!(cut_instances(&doc).is_empty());
}

/// A chain longer than any stack is measured all the same, and one finding
/// names the place to flatten.
#[test]
fn a_chain_of_thousands_is_measured_without_a_stack() {
    let masters = 5_000;
    let chain = |i: usize| {
        let content = match i + 1 {
            next if next < masters => vec![instance(&format!("r{i}"), &format!("c{next}"))],
            _ => vec![],
        };
        master(&format!("c{i}"), 1, content)
    };
    let state = state((0..masters).map(chain).collect());
    let first_whole = masters - MAX_NODE_DEPTH;
    assert_eq!(cut_instances(&state.doc), [format!("r{}", first_whole - 1)]);
    let around = |id: usize| [state.doc.children.get(id).expect("master")];
    let nodes = [instance("n", &format!("c{}", masters - 1))];
    let fits = |id| shown::fits_expanded(&state.doc, &state.components, None, &around(id), &nodes);
    assert!(fits(0));
    // Level 127 of the chain has room for one more, level 128 has not.
    assert!(fits(MAX_NODE_DEPTH - 2));
    assert!(!fits(MAX_NODE_DEPTH - 1));
    // Below that nothing is drawn as it is.
    assert!(fits(MAX_NODE_DEPTH));
}

/// 400 boards of 50 nodes, 100 components, an instance in every tenth node.
#[test]
#[ignore = "timing probe; prints what the checks of an edit cost"]
fn cost_on_twenty_thousand_nodes() {
    let mut roots: Vec<PenNode> = (0..100)
        .map(|i| master(&format!("m{i}"), 5, vec![]))
        .collect();
    roots.extend((0..400).map(|board| {
        let children = (0..50)
            .map(|i| match i % 10 {
                0 => instance(&format!("i{board}-{i}"), &format!("m{}", (board + i) % 100)),
                _ => master(&format!("n{board}-{i}"), 1, vec![]),
            })
            .collect();
        master(&format!("b{board}"), 1, children)
    }));
    let state = state(roots);
    let time = |what: &str, check: &dyn Fn()| {
        let start = std::time::Instant::now();
        (0..20).for_each(|_| check());
        println!("{what}: {:?}", start.elapsed() / 20);
    };
    let plain = [master("p", 1, vec![])];
    let shown = [instance("p", "m0")];
    let (board, last) = (NodeId::new("b0"), NodeId::new("b399"));
    time("plain node, first board", &|| {
        assert!(state.fits_under(Some(&board), &plain).is_ok())
    });
    time("plain node, last board", &|| {
        assert!(state.fits_under(Some(&last), &plain).is_ok())
    });
    time("instance at the page root", &|| {
        assert!(state.fits_under(None, &shown).is_ok())
    });
    time("instance into a component", &|| {
        assert!(state.fits_under(Some(&last), &shown).is_ok())
    });
    time("whole document on open", &|| {
        assert!(cut_instances(&state.doc).is_empty())
    });
}
