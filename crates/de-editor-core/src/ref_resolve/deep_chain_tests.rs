//! Components that each hold an instance of the next (#511): every authored
//! tree is flat, the expanded one would be thousands of levels deep.

use super::*;
use crate::nesting_depth::{document_depth, forest_depth, DOCUMENT_STACK_BYTES, MAX_NODE_DEPTH};
use crate::node_id::NodeId;
use crate::pen_node_ext::PenNodeExt;
use crate::selection_scale::{ScaleRequest, ScaleTarget};
use crate::EditorState;

/// Past every stack a thread here has: a level of the expansion takes tens
/// of KiB in a debug build and over ten in a release.
const CHAIN: usize = 3_000;

/// `components` masters, `c0` showing `c1` and so on, each `height` levels
/// of frames with the next instance in the deepest one.
fn chain(components: usize, height: usize) -> PenDocument {
    let mut doc = EditorState::new().doc;
    doc.children = (0..components)
        .map(|i| {
            let mut content = if i + 1 < components {
                node(serde_json::json!({
                    "type": "ref", "id": format!("r{i}"), "ref": format!("c{}", i + 1)
                }))
            } else {
                node(serde_json::json!({
                    "type": "rectangle", "id": "leaf", "width": 1, "height": 1
                }))
            };
            for level in (0..height).rev() {
                let id = match level {
                    0 => format!("c{i}"),
                    _ => format!("c{i}-{level}"),
                };
                let mut frame = node(serde_json::json!({
                    "type": "frame", "id": id, "width": 9, "height": 9
                }));
                *frame.children_mut_or_insert().expect("container") = vec![content];
                content = frame;
            }
            if let PenNode::Frame(frame) = &mut content {
                frame.reusable = Some(true);
            }
            content
        })
        .collect();
    doc
}

fn node(json: Value) -> PenNode {
    serde_json::from_value(json).expect("test node")
}

/// A thread's own overflow takes the whole process, so a regression shows
/// as this test binary dying, on a stack of a known size.
fn on_document_stack(test: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(DOCUMENT_STACK_BYTES)
        .spawn(test)
        .expect("spawn")
        .join()
        .expect("fits the document stack");
}

#[test]
fn a_long_chain_of_components_stops_at_the_limit() {
    on_document_stack(|| {
        let doc = chain(CHAIN, 1);
        let whole = resolve_refs_for_canvas(&doc);
        assert_eq!(document_depth(&whole), MAX_NODE_DEPTH);
        assert!(!roots_have_refs(&whole.children));

        let root = &doc.children[..1];
        let roots = resolve_refs_for_canvas_roots(root, &doc);
        assert_eq!(forest_depth(&roots), MAX_NODE_DEPTH);
        let library = ComponentLibrary::from_document(&doc);
        assert_eq!(
            resolve_refs_for_canvas_roots_with_components(root, &library, &doc),
            roots
        );
        assert_eq!(RefExpander::new(root, &doc).expand(&root[0]), roots);
        let paths = crate::instance_path::expand_instances_with_paths(root, &doc);
        assert_eq!(forest_depth(&paths), MAX_NODE_DEPTH);
    });
}

#[test]
fn tall_components_are_cut_inside_one() {
    on_document_stack(|| {
        // The third master is cut 28 levels down.
        let doc = chain(40, 50);
        let roots = resolve_refs_for_canvas_roots(&doc.children[..1], &doc);
        assert_eq!(forest_depth(&roots), MAX_NODE_DEPTH);
        // Two of them fit and are drawn whole, the leaf included.
        let doc = chain(2, 50);
        let roots = resolve_refs_for_canvas_roots(&doc.children[..1], &doc);
        assert_eq!(forest_depth(&roots), 101);
    });
}

/// The canvas ids, the layer namer and the Scale tool follow instances on
/// their own.
#[test]
fn walks_that_expand_by_themselves_stop_too() {
    on_document_stack(|| {
        let mut state = EditorState::from_document(chain(CHAIN, 1));
        let anchor = NodeId::new("r0__nothing-by-this-name");
        assert!(crate::instance_anchor::locate_anchor(&state.doc, &anchor).is_none());

        state.doc = chain(40, 100);
        for root in state.naming_page().roots() {
            assert!(forest_depth(std::slice::from_ref(root)) <= MAX_NODE_DEPTH);
        }
        let request = ScaleRequest {
            targets: vec![ScaleTarget {
                node_id: NodeId::new("c0"),
                pivot: Some((0.0, 0.0)),
            }],
            factor: 2.0,
            variables: Default::default(),
        };
        let _ = state.scale_nodes(&request);
        assert!(document_depth(&state.doc) <= MAX_NODE_DEPTH);
    });
}

/// The entry replaces the node by its key, and its own child has that key
/// too: applying it again and again never ends.
#[test]
fn a_replacement_that_holds_its_own_key_ends() {
    on_document_stack(|| {
        let mut doc = chain(1, 2);
        let instance = node(serde_json::json!({
            "type": "ref", "id": "i", "ref": "c0", "descendants": {
                "c0-1": {"type": "frame", "id": "c0-1", "children": [
                    {"type": "frame", "id": "c0-1"}]}}
        }));
        doc.children.push(instance);
        let roots = resolve_refs_for_canvas_roots(&doc.children[1..], &doc);
        assert_eq!(forest_depth(&roots), MAX_NODE_DEPTH);
        assert!(materialize_instance(&doc.children[1], &doc.children[0]).is_none());
    });
}
