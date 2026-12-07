//! Pasting a `nodes/v2` payload (#445): merge what the nodes need, paste
//! them like the in-process clipboard, or restore everything.
//!
//! - A master whose root id the component registry already holds is the
//!   document's own and is never overwritten.
//! - A master whose ids clash with other nodes of the document gets fresh
//!   ids (subtree and instance-owned content); the pasted nodes' (and the
//!   other merged masters') `ref`s and the first segment of their
//!   `descendants` keys follow. The limit: a `descendants` key into a
//!   master's *instance-owned* content keeps its old id (only structural
//!   children are mapped).
//! - A variable the document already has is kept as is; one under another
//!   type is also reported in [`NodePasteOutcome::variable_conflicts`].
//! - Theme axes the merged variables use are added when missing (the whole
//!   axis, in the source's order) or extended with the missing names.
//! - One undo step. If the paste fails or lands nothing, the document,
//!   selection, history and node clipboard are exactly as before.

use std::collections::{HashMap, HashSet};

use jian_ops_schema::node::PenNode;
use serde_json::Value;

use crate::components::ComponentLibrary;
use crate::id_allocator::{IdAllocator, SequentialIdAllocator};
use crate::instance_descendants::PATH_SEPARATOR;
use crate::node_clipboard_payload::{
    next_clipboard_generation, used_theme_names, NodeClipboardPayload, NodePasteOutcome,
    NodePayloadError,
};
use crate::node_id::NodeId;
use crate::pen_node_ext::PenNodeExt;
use crate::state::EditorState;
use crate::walkers;

impl EditorState {
    /// Paste a `nodes/v2` payload at `offset_doc_px` (see the module docs).
    pub fn paste_node_payload(
        &mut self,
        payload: NodeClipboardPayload,
        next_id: &mut u64,
        offset_doc_px: f64,
    ) -> Result<NodePasteOutcome, NodePayloadError> {
        let mut allocator = SequentialIdAllocator::for_document(&self.doc, *next_id)?;
        let outcome =
            self.paste_node_payload_with_allocator(payload, &mut allocator, offset_doc_px)?;
        if !outcome.ids.is_empty() {
            *next_id = allocator.next_counter();
        }
        Ok(outcome)
    }

    /// Allocator-aware form of [`Self::paste_node_payload`].
    pub fn paste_node_payload_with_allocator(
        &mut self,
        payload: NodeClipboardPayload,
        allocator: &mut dyn IdAllocator,
        offset_doc_px: f64,
    ) -> Result<NodePasteOutcome, NodePayloadError> {
        let NodeClipboardPayload {
            mut nodes,
            masters,
            variables,
            themes,
            ..
        } = payload;
        // Planning mints ids but changes no state.
        let (mut new_masters, remap) = self.plan_master_merge(masters, allocator)?;
        if !remap.is_empty() {
            nodes = remap_refs(&nodes, &remap)?;
            new_masters = remap_refs(&new_masters, &remap)?;
        }

        let snapshot = self.snapshot_for_history();
        let saved_clipboard = std::mem::take(&mut self.clipboard);
        let saved_generation = self.clipboard_generation;
        let mut outcome = NodePasteOutcome::default();

        let merged =
            self.merge_into_document(new_masters, variables, themes, allocator, &mut outcome);
        let pasted = match merged {
            Ok(()) => {
                self.clipboard = nodes;
                self.clipboard_generation = next_clipboard_generation();
                self.paste_clipboard_with_allocator(allocator, offset_doc_px)
                    .map_err(NodePayloadError::from)
            }
            Err(error) => Err(error),
        };
        match pasted {
            Ok(ids) if !ids.is_empty() => {
                self.history_push_past(snapshot);
                outcome.ids = ids;
                Ok(outcome)
            }
            other => {
                self.restore(snapshot);
                self.clipboard = saved_clipboard;
                self.clipboard_generation = saved_generation;
                other.map(|_| NodePasteOutcome::default())
            }
        }
    }

    fn merge_into_document(
        &mut self,
        new_masters: Vec<PenNode>,
        variables: std::collections::BTreeMap<
            String,
            jian_ops_schema::variable::VariableDefinition,
        >,
        themes: std::collections::BTreeMap<String, Vec<String>>,
        allocator: &mut dyn IdAllocator,
        outcome: &mut NodePasteOutcome,
    ) -> Result<(), NodePayloadError> {
        if !new_masters.is_empty()
            && self.append_components_page_masters_with_allocator(new_masters, allocator)? > 0
        {
            self.components = ComponentLibrary::from_document(&self.doc);
        }
        if variables.is_empty() {
            return Ok(());
        }
        let document_variables = self.doc.variables.get_or_insert_with(Default::default);
        // Only the variables actually added bring their theme axes; a
        // variable kept local keeps the document's own themes.
        let mut added = std::collections::BTreeMap::new();
        for (name, definition) in variables {
            match document_variables.get(&name) {
                Some(local) => {
                    if local.kind != definition.kind {
                        outcome.variable_conflicts.push(name);
                    }
                }
                None => {
                    added.insert(name.clone(), definition.clone());
                    document_variables.insert(name, definition);
                }
            }
        }
        let used = used_theme_names(&added);
        if !used.is_empty() {
            let document_themes = self.doc.themes.get_or_insert_with(Default::default);
            for (axis, names) in used {
                match document_themes.get_mut(&axis) {
                    Some(local) => {
                        for name in names {
                            if !local.contains(&name) {
                                local.push(name);
                            }
                        }
                    }
                    None => {
                        let full = themes
                            .get(&axis)
                            .cloned()
                            .unwrap_or_else(|| names.into_iter().collect());
                        document_themes.insert(axis, full);
                    }
                }
            }
        }
        Ok(())
    }

    /// The payload masters the document needs, and the id renames of those
    /// that had to be re-minted. Changes no state (ids come from
    /// `allocator`).
    fn plan_master_merge(
        &self,
        masters: Vec<PenNode>,
        allocator: &mut dyn IdAllocator,
    ) -> Result<(Vec<PenNode>, HashMap<String, String>), NodePayloadError> {
        let mut taken: HashSet<NodeId> = self.collect_node_ids();
        let mut ordered: Vec<(usize, PenNode)> = masters
            .into_iter()
            .map(|master| (subtree_ids(&master).len(), master))
            .collect();
        // A component set before its variants, so a variant listed on its
        // own is recognised as already merged.
        ordered.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
        let mut merged_original: HashSet<NodeId> = HashSet::new();
        let mut merge = Vec::new();
        let mut renames = HashMap::new();
        for (_, master) in ordered {
            let root = NodeId::new(master.id_str());
            if self.is_same_master(&master) || merged_original.contains(&root) {
                continue;
            }
            let ids = subtree_ids(&master);
            if ids.iter().any(|id| taken.contains(id)) {
                let fresh = walkers::deep_clone_with_allocator(&master, allocator, &mut taken)?;
                crate::kit_master::zip_ids(&master, &fresh, &mut renames);
                merged_original.extend(ids);
                merge.push(fresh);
            } else {
                taken.extend(ids.iter().cloned());
                merged_original.extend(ids);
                merge.push(master);
            }
        }
        Ok((merge, renames))
    }

    /// Whether the document already holds `master` itself: a registered
    /// component under its id with the same structure (compared without the
    /// root's position, which differs from page to page). Ids alone are not
    /// enough: sequential ids repeat across processes for unrelated nodes.
    fn is_same_master(&self, master: &PenNode) -> bool {
        let root = NodeId::new(master.id_str());
        if self.components.find_by_id(&root).is_none() {
            return false;
        }
        let Some(local) = crate::ref_resolve::find_component_node(&self.doc, master.id_str())
        else {
            return false;
        };
        match (comparable(&local), comparable(master)) {
            (Some(local), Some(master)) => local == master,
            _ => false,
        }
    }
}

/// A node as JSON without its root position.
fn comparable(node: &PenNode) -> Option<Value> {
    let mut value = serde_json::to_value(node).ok()?;
    let map = value.as_object_mut()?;
    map.remove("x");
    map.remove("y");
    Some(value)
}

fn subtree_ids(node: &PenNode) -> HashSet<NodeId> {
    let mut ids = HashSet::new();
    walkers::collect_ids(std::slice::from_ref(node), &mut ids);
    ids
}

/// `nodes` with every `ref` to a renamed master pointed at the new id and
/// the first segment of its `descendants` keys renamed with it.
fn remap_refs(
    nodes: &[PenNode],
    renames: &HashMap<String, String>,
) -> Result<Vec<PenNode>, NodePayloadError> {
    let mut value = serde_json::to_value(nodes).map_err(NodePayloadError::Encode)?;
    rewrite_refs(&mut value, renames);
    serde_json::from_value(value).map_err(NodePayloadError::Decode)
}

fn rewrite_refs(value: &mut Value, renames: &HashMap<String, String>) {
    match value {
        Value::Object(map) => {
            if map.get("type").and_then(Value::as_str) == Some("ref") {
                let renamed = map
                    .get("ref")
                    .and_then(Value::as_str)
                    .and_then(|target| renames.get(target))
                    .cloned();
                if let Some(new_target) = renamed {
                    map.insert("ref".into(), Value::String(new_target));
                    if let Some(Value::Object(descendants)) = map.get_mut("descendants") {
                        let old = std::mem::take(descendants);
                        for (key, entry) in old {
                            descendants.insert(rename_path_head(&key, renames), entry);
                        }
                    }
                }
            }
            map.values_mut().for_each(|v| rewrite_refs(v, renames));
        }
        Value::Array(items) => items.iter_mut().for_each(|v| rewrite_refs(v, renames)),
        _ => {}
    }
}

/// `key` with its first `/`-separated segment renamed.
fn rename_path_head(key: &str, renames: &HashMap<String, String>) -> String {
    let (head, rest) = match key.split_once(PATH_SEPARATOR) {
        Some((head, rest)) => (head, Some(rest)),
        None => (key, None),
    };
    let head = renames.get(head).map_or(head, String::as_str);
    match rest {
        Some(rest) => format!("{head}{PATH_SEPARATOR}{rest}"),
        None => head.to_string(),
    }
}
