//! Authored-id subtree insertion for layered design skeletons.

use std::collections::HashSet;

use crate::nesting_depth::{check_node_depth, forest_depth, NestingRefusal};
use crate::node_id::NodeId;
use crate::pen_node_ext::PenNodeExt;
use crate::state::EditorState;
use crate::walkers;
use jian_ops_schema::node::PenNode;

impl EditorState {
    pub(crate) fn cmd_insert_authored_subtree(
        &mut self,
        nodes: Vec<PenNode>,
        parent_id: &NodeId,
    ) -> bool {
        self.cmd_insert_authored_subtree_with_root_policy(nodes, parent_id, true)
    }

    pub(crate) fn cmd_insert_authored_subtree_preserving_roots(
        &mut self,
        nodes: Vec<PenNode>,
        parent_id: &NodeId,
    ) -> bool {
        self.cmd_insert_authored_subtree_with_root_policy(nodes, parent_id, false)
    }

    fn cmd_insert_authored_subtree_with_root_policy(
        &mut self,
        nodes: Vec<PenNode>,
        parent_id: &NodeId,
        replace_empty_root: bool,
    ) -> bool {
        if nodes.is_empty() {
            return false;
        }
        let mut nodes = nodes;
        let replacement = replace_empty_root
            .then(|| {
                crate::command_root_replace::prepare_root_frame_replacement(
                    self.active_children(),
                    &mut nodes,
                    parent_id,
                )
            })
            .flatten();
        // Accept any container (matches `cmd_insert_subtree`), including an
        // empty one whose `children` is still `None` — the insert below
        // initializes it via `children_mut()` (`get_or_insert_with`).
        let mut parent_path = None;
        if parent_id.is_real() {
            let Some(path) = self.parent_path(parent_id) else {
                return false;
            };
            match walkers::node_at(self.active_children(), &path) {
                Some(parent) if parent.is_container() => parent_path = Some(path),
                _ => return false,
            }
        }
        // The path holds one index per level down to the parent (#464).
        let level = parent_path.as_ref().map_or(0, Vec::len);
        let fits = check_node_depth(level + forest_depth(&nodes)).map_err(NestingRefusal::from);
        if !self.admits(fits) {
            return false;
        }
        let path = parent_path.as_deref().unwrap_or_default();
        let around = walkers::nodes_on(self.active_children(), path);
        let fits = self.check_expanded(&around, &nodes);
        if !self.admits(fits) {
            return false;
        }

        let mut incoming = HashSet::new();
        if !nodes
            .iter()
            .all(|node| collect_authored_ids(node, &mut incoming))
        {
            return false;
        }
        let leaving = replacement
            .as_ref()
            .map(crate::command_root_replace::replacement_node_id);
        if !self.ids_are_free(&incoming, leaving) {
            return false;
        }
        match replacement {
            // The replaced root's ids leave with it.
            Some(_) => {
                self.forget_known_ids();
                self.forget_instance_uses();
            }
            None => {
                self.note_known_nodes(&nodes);
                self.note_placed_uses(parent_path.as_deref().unwrap_or_default(), &nodes);
            }
        }

        if let Some(path) = parent_path {
            let Some(parent) = walkers::node_at_mut(self.active_children_mut(), &path) else {
                return false;
            };
            let Some(children) = parent.children_mut_or_insert() else {
                return false;
            };
            children.extend(nodes);
        } else {
            let roots = self.active_children_mut();
            if let Some(replacement) = replacement.as_ref() {
                if !crate::command_root_replace::remove_root_frame_replacement(roots, replacement) {
                    return false;
                }
            }
            roots.extend(nodes);
        }
        true
    }
}

fn collect_authored_ids<'a>(node: &'a PenNode, incoming: &mut HashSet<&'a str>) -> bool {
    // Every authored node MUST carry a valid (non-empty), doc-unique id — that
    // is the whole point of the authored path (vs `cmd_insert_subtree`, which
    // remaps ids and so tolerates an empty/garbage id). Callers that mint ids
    // (e.g. `batch_design`, which assigns a fresh `n{N}` to every node via
    // `remap_subtree_ids_mapping` before emitting `InsertAuthoredSubtree`)
    // always satisfy this; an empty id here is a malformed input and rejected.
    let id = node.id_str();
    !id.is_empty()
        && incoming.insert(id)
        && node
            .children()
            .into_iter()
            .flatten()
            .all(|child| collect_authored_ids(child, incoming))
}
