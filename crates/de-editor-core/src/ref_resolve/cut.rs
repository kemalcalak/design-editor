//! Where an expansion stops (#511).
//!
//! The nesting limit counts authored levels, and components that each hold
//! an instance of the next expand far past it without any tree being deep.
//! Layout, paint and every export recurse over the expanded tree, so it
//! keeps to the same limit: nodes below [`MAX_NODE_DEPTH`] are left out.
//! A document like that still opens and draws down to there; the edits that
//! would make one are refused, and `nesting_depth::cut_instances` names the
//! instances it happens to.
//!
//! Nothing here recurses: it runs on the trees that are too deep for it.

use crate::nesting_depth::MAX_NODE_DEPTH;
use crate::pen_node_ext::PenNodeExt;
use jian_ops_schema::node::PenNode;
use serde_json::{Map, Value};

/// Remove everything deeper than the limit below `node`, a serialized node
/// that stands at `level`.
pub(crate) fn cut_json(node: &mut Map<String, Value>, level: usize) {
    let mut open = vec![(node, level)];
    while let Some((node, level)) = open.pop() {
        if level >= MAX_NODE_DEPTH {
            node.remove("children");
        } else if let Some(Value::Array(children)) = node.get_mut("children") {
            let children = children.iter_mut().filter_map(Value::as_object_mut);
            open.extend(children.map(|child| (child, level + 1)));
        }
    }
}

/// [`cut_json`] on a typed node.
pub(super) fn cut_node(node: &mut PenNode, level: usize) {
    let mut open = vec![(node, level)];
    while let Some((node, level)) = open.pop() {
        let Some(children) = node.children_mut() else {
            continue;
        };
        if level >= MAX_NODE_DEPTH {
            children.clear();
        } else {
            open.extend(children.iter_mut().map(|child| (child, level + 1)));
        }
    }
}

/// Whether the serialized node `node` alone is higher than the limit.
pub(super) fn too_deep(node: &Map<String, Value>) -> bool {
    let mut open = vec![(node, 1)];
    while let Some((node, level)) = open.pop() {
        if level > MAX_NODE_DEPTH {
            return true;
        }
        let children = node.get("children").and_then(Value::as_array);
        let children = children.into_iter().flatten().filter_map(Value::as_object);
        open.extend(children.map(|child| (child, level + 1)));
    }
    false
}
