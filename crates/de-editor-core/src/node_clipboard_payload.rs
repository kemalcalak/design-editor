//! Nodes on the system clipboard, for pasting across editor windows and
//! processes (#445).
//!
//! The `nodes/v2` marker (`crate::node_clipboard_marker`) carries a base64
//! JSON document with the copied nodes plus what they need outside their
//! own document:
//!
//! - `masters`: the component masters their `ref` instances name
//!   (transitively; a master's own instances count);
//! - `variables`: the design variables their `$name` values reference;
//! - images need nothing extra: in memory every image is an inline `data:`
//!   URL on the node that uses it (`op-image:` table references exist only
//!   in saved files), so the nodes already hold their pixels.
//!
//! Paste prefers the payload: it validates, then in one undo step merges
//! the masters (onto the `Components` page) and variables the document
//! lacks (an id or name the document already has is never overwritten),
//! replaces the in-process node clipboard with the payload's nodes and
//! runs the ordinary paste, which re-mints every node id. A copy larger
//! than [`MAX_NODE_PAYLOAD_BYTES`] writes only the `v1` marker and stays
//! in-process.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use jian_ops_schema::node::PenNode;
use jian_ops_schema::variable::VariableDefinition;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::components::ComponentLibrary;
use crate::id_allocator::SequentialIdAllocator;
use crate::node_clipboard_marker::{node_clipboard_payload_base64, node_clipboard_payload_html};
pub use crate::node_clipboard_payload_error::NodePayloadError;
use crate::node_id::NodeId;
use crate::pen_node_ext::PenNodeExt;
use crate::state::EditorState;
use crate::walkers;

/// Largest base64 payload written to the system clipboard (12 MiB). Past
/// it the copy stays in-process: serializing and handing the OS a huge
/// string on every Cmd+C costs more than a cross-window paste is worth.
pub const MAX_NODE_PAYLOAD_BYTES: usize = 12 * 1024 * 1024;

/// A decoded `nodes/v2` payload.
#[derive(Debug, Deserialize)]
pub struct NodeClipboardPayload {
    nodes: Vec<PenNode>,
    #[serde(default)]
    masters: Vec<PenNode>,
    #[serde(default)]
    variables: BTreeMap<String, VariableDefinition>,
}

impl NodeClipboardPayload {
    /// The payload of a `v2` marker in system-clipboard `html`: `Ok(None)`
    /// when the HTML holds none (`v1`, other apps), an error when it holds
    /// one that cannot be read.
    pub fn from_html(html: &str) -> Result<Option<Self>, NodePayloadError> {
        let Some(encoded) = node_clipboard_payload_base64(html) else {
            return Ok(None);
        };
        if encoded.len() > MAX_NODE_PAYLOAD_BYTES {
            return Err(NodePayloadError::TooLarge {
                bytes: encoded.len(),
                cap: MAX_NODE_PAYLOAD_BYTES,
            });
        }
        let json = STANDARD.decode(encoded).map_err(NodePayloadError::Base64)?;
        let payload: Self = serde_json::from_slice(&json).map_err(NodePayloadError::Decode)?;
        Ok((!payload.nodes.is_empty()).then_some(payload))
    }

    /// The copied nodes.
    pub fn nodes(&self) -> &[PenNode] {
        &self.nodes
    }
}

impl EditorState {
    /// The `nodes/v2` marker HTML for the current node clipboard, or why
    /// there is none (the caller then writes the `v1` marker).
    pub fn node_clipboard_html(&self) -> Result<String, NodePayloadError> {
        self.node_clipboard_html_capped(MAX_NODE_PAYLOAD_BYTES)
    }

    pub(crate) fn node_clipboard_html_capped(
        &self,
        cap: usize,
    ) -> Result<String, NodePayloadError> {
        if self.clipboard.is_empty() {
            return Err(NodePayloadError::NothingCopied);
        }
        let nodes = self
            .clipboard
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<Vec<_>, _>>()
            .map_err(NodePayloadError::Encode)?;
        let masters = self.referenced_masters(&nodes)?;
        let variables = self.referenced_variables(nodes.iter().chain(masters.iter()))?;
        let mut document = Map::new();
        document.insert("nodes".into(), Value::Array(nodes));
        if !masters.is_empty() {
            document.insert("masters".into(), Value::Array(masters));
        }
        if !variables.is_empty() {
            document.insert("variables".into(), Value::Object(variables));
        }
        let json =
            serde_json::to_vec(&Value::Object(document)).map_err(NodePayloadError::Encode)?;
        let encoded_len = json.len().div_ceil(3) * 4;
        if encoded_len > cap {
            return Err(NodePayloadError::TooLarge {
                bytes: encoded_len,
                cap,
            });
        }
        Ok(node_clipboard_payload_html(&STANDARD.encode(json)))
    }

    /// The component masters `nodes` (serialized) name through `ref`,
    /// transitively, as serialized nodes. A ref whose master this document
    /// does not hold is left out.
    fn referenced_masters(&self, nodes: &[Value]) -> Result<Vec<Value>, NodePayloadError> {
        let mut pending: Vec<String> = Vec::new();
        for node in nodes {
            collect_ref_targets(node, &mut pending);
        }
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut masters = Vec::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id.clone()) {
                continue;
            }
            let Some(master) = crate::ref_resolve::find_component_node(&self.doc, &id) else {
                continue;
            };
            let value = serde_json::to_value(&master).map_err(NodePayloadError::Encode)?;
            collect_ref_targets(&value, &mut pending);
            masters.push(value);
        }
        Ok(masters)
    }

    /// The document variables any string in `roots` names as `$name`.
    fn referenced_variables<'a>(
        &self,
        roots: impl Iterator<Item = &'a Value>,
    ) -> Result<Map<String, Value>, NodePayloadError> {
        let mut out = Map::new();
        let Some(variables) = self.doc.variables.as_ref().filter(|v| !v.is_empty()) else {
            return Ok(out);
        };
        let mut names = BTreeSet::new();
        for root in roots {
            collect_variable_names(root, variables, &mut names);
        }
        for name in names {
            if let Some(definition) = variables.get(&name) {
                let value = serde_json::to_value(definition).map_err(NodePayloadError::Encode)?;
                out.insert(name, value);
            }
        }
        Ok(out)
    }

    /// Paste a `nodes/v2` payload at `offset_doc_px`: one undo step that
    /// merges the masters and variables the document lacks, then pastes the
    /// payload's nodes like the in-process clipboard (fresh ids, anchored
    /// to the selection). Validated before anything changes, so an error
    /// leaves the document untouched and the caller can fall back to the
    /// in-process clipboard.
    pub fn paste_node_payload(
        &mut self,
        payload: NodeClipboardPayload,
        next_id: &mut u64,
        offset_doc_px: f64,
    ) -> Result<Vec<NodeId>, NodePayloadError> {
        let NodeClipboardPayload {
            nodes,
            masters,
            variables,
        } = payload;
        let new_masters = self.masters_to_merge(masters)?;
        let mut allocator = SequentialIdAllocator::for_document(&self.doc, *next_id)?;
        self.commit_history();
        if !new_masters.is_empty()
            && self.append_components_page_masters_with_allocator(new_masters, &mut allocator)? > 0
        {
            self.components = ComponentLibrary::from_document(&self.doc);
        }
        if !variables.is_empty() {
            let document_variables = self.doc.variables.get_or_insert_with(Default::default);
            for (name, definition) in variables {
                document_variables.entry(name).or_insert(definition);
            }
        }
        self.clipboard = nodes;
        let ids = self.paste_clipboard_with_allocator(&mut allocator, offset_doc_px)?;
        *next_id = allocator.next_counter();
        Ok(ids)
    }

    /// The payload masters the document does not hold yet. A master whose
    /// root id exists is the document's own (never overwritten); one that
    /// is new but whose subtree reuses an id of the document is refused.
    fn masters_to_merge(&self, masters: Vec<PenNode>) -> Result<Vec<PenNode>, NodePayloadError> {
        let mut taken: HashSet<NodeId> = self.collect_node_ids();
        let mut ordered: Vec<(usize, PenNode)> = masters
            .into_iter()
            .map(|master| (subtree_size(&master), master))
            .collect();
        // A component set before its variants, so a variant listed on its
        // own is recognised as already merged.
        ordered.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
        let mut merge = Vec::new();
        for (_, master) in ordered {
            if taken.contains(&NodeId::new(master.id_str())) {
                continue;
            }
            let mut ids = HashSet::new();
            walkers::collect_ids(std::slice::from_ref(&master), &mut ids);
            if let Some(id) = ids.iter().find(|id| taken.contains(*id)) {
                return Err(NodePayloadError::IdCollision {
                    id: id.as_str().to_string(),
                });
            }
            taken.extend(ids);
            merge.push(master);
        }
        Ok(merge)
    }
}

fn subtree_size(node: &PenNode) -> usize {
    let mut ids = HashSet::new();
    walkers::collect_ids(std::slice::from_ref(node), &mut ids);
    ids.len()
}

/// Every `ref` instance target in a serialized node (instances nested in
/// children, slots and `descendants` replacements included).
fn collect_ref_targets(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if map.get("type").and_then(Value::as_str) == Some("ref") {
                if let Some(target) = map.get("ref").and_then(Value::as_str) {
                    out.push(target.to_string());
                }
            }
            map.values().for_each(|v| collect_ref_targets(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| collect_ref_targets(v, out)),
        _ => {}
    }
}

/// Every `$name` string in `value` that names a document variable.
fn collect_variable_names(
    value: &Value,
    variables: &BTreeMap<String, VariableDefinition>,
    out: &mut BTreeSet<String>,
) {
    match value {
        Value::String(text) => {
            if let Some(name) = text.strip_prefix('$') {
                if variables.contains_key(name) {
                    out.insert(name.to_string());
                }
            }
        }
        Value::Object(map) => map
            .values()
            .for_each(|v| collect_variable_names(v, variables, out)),
        Value::Array(items) => items
            .iter()
            .for_each(|v| collect_variable_names(v, variables, out)),
        _ => {}
    }
}

#[cfg(test)]
#[path = "node_clipboard_payload_tests.rs"]
mod tests;
