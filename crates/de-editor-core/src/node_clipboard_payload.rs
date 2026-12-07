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
//! - `themes`: the full theme axes those variables' themed values use;
//! - images need nothing extra: in memory every image is an inline `data:`
//!   URL on the node that uses it (`op-image:` table references exist only
//!   in saved files), so the nodes already hold their pixels.
//!
//! The paste side (merge rules, rollback, id re-minting) is in
//! `crate::node_clipboard_payload_paste`.
//!
//! The payload names its source ([`PayloadSource`]: a per-process random
//! token plus the process-wide copy sequence number of the copy). A paste in
//! the same process whose own buffer is at least as new as the payload (an
//! MCP `copy_selected` after Cmd+C) pastes the buffer, exactly as before; an
//! empty or older buffer (another window of this process copied since) and
//! any other process paste the payload. A copy whose payload would exceed
//! [`MAX_NODE_PAYLOAD_BYTES`] writes only the `v1` marker and stays
//! in-process.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use jian_ops_schema::node::PenNode;
use jian_ops_schema::variable::{VariableDefinition, VariableValue};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::node_clipboard_marker::{node_clipboard_payload_base64, node_clipboard_payload_html};
pub use crate::node_clipboard_payload_error::NodePayloadError;
use crate::node_id::NodeId;
use crate::pen_node_ext::PenNodeExt;
use crate::state::EditorState;

/// Largest base64 payload written to the system clipboard (12 MiB). Past
/// it the copy stays in-process: serializing and handing the OS a huge
/// string on every Cmd+C costs more than a cross-window paste is worth.
pub const MAX_NODE_PAYLOAD_BYTES: usize = 12 * 1024 * 1024;

/// Process-wide copy sequence; 0 means "never copied".
static COPY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// The next copy sequence number (every in-process node copy takes one).
pub(crate) fn next_clipboard_generation() -> u64 {
    COPY_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1
}

/// A random token naming this process. A pid would do on native but
/// `std::process::id` is unsupported on wasm32, which this crate must keep
/// building for; `RandomState` is seeded randomly per process everywhere.
pub(crate) fn process_token() -> u64 {
    static TOKEN: OnceLock<u64> = OnceLock::new();
    *TOKEN.get_or_init(|| {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u64(0x445);
        // Never 0: that is what a payload without a source decodes to.
        hasher.finish() | 1
    })
}

/// Which process and which copy wrote a payload.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PayloadSource {
    #[serde(rename = "p")]
    pub(crate) process: u64,
    #[serde(rename = "g")]
    pub(crate) generation: u64,
}

/// A decoded `nodes/v2` payload.
#[derive(Debug, Deserialize)]
pub struct NodeClipboardPayload {
    pub(crate) nodes: Vec<PenNode>,
    #[serde(default)]
    pub(crate) masters: Vec<PenNode>,
    #[serde(default)]
    pub(crate) variables: BTreeMap<String, VariableDefinition>,
    #[serde(default)]
    pub(crate) themes: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub(crate) source: PayloadSource,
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

/// What a payload paste did.
#[derive(Debug, Default)]
pub struct NodePasteOutcome {
    /// The new node ids (empty when nothing could be pasted; the document
    /// is then unchanged).
    pub ids: Vec<NodeId>,
    /// Variables the document already had under another type: the local
    /// one was kept, so pasted nodes bound to it may look different.
    pub variable_conflicts: Vec<String>,
}

impl EditorState {
    /// The `nodes/v2` marker HTML for the current node clipboard, or why
    /// there is none (the caller then writes the `v1` marker).
    pub fn node_clipboard_html(&self) -> Result<String, NodePayloadError> {
        self.node_clipboard_html_with(MAX_NODE_PAYLOAD_BYTES, self.clipboard_source())
    }

    /// Whether a paste of `payload` should use this state's own node
    /// clipboard instead: the payload was written by this process and this
    /// state's buffer is at least as new as it (e.g. an MCP `copy_selected`
    /// after the Cmd+C that wrote it).
    pub fn prefers_in_process_clipboard(&self, payload: &NodeClipboardPayload) -> bool {
        payload.source.process == process_token()
            && !self.clipboard.is_empty()
            && self.clipboard_generation >= payload.source.generation
    }

    pub(crate) fn clipboard_source(&self) -> PayloadSource {
        PayloadSource {
            process: process_token(),
            generation: self.clipboard_generation,
        }
    }

    pub(crate) fn node_clipboard_html_with(
        &self,
        cap: usize,
        source: PayloadSource,
    ) -> Result<String, NodePayloadError> {
        if self.clipboard.is_empty() {
            return Err(NodePayloadError::NothingCopied);
        }
        // Bail before serializing anything when the nodes alone are clearly
        // over the cap.
        let floor = size_floor(&self.clipboard).div_ceil(3) * 4;
        if floor > cap {
            return Err(NodePayloadError::TooLarge { bytes: floor, cap });
        }
        let nodes = self
            .clipboard
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<Vec<_>, _>>()
            .map_err(NodePayloadError::Encode)?;
        let masters = self.referenced_masters(&nodes)?;
        let variables = self.referenced_variables(nodes.iter().chain(masters.iter()));
        let themes = self.referenced_themes(&variables);
        let mut document = Map::new();
        document.insert("nodes".into(), Value::Array(nodes));
        if !masters.is_empty() {
            document.insert("masters".into(), Value::Array(masters));
        }
        if !variables.is_empty() {
            document.insert(
                "variables".into(),
                serde_json::to_value(&variables).map_err(NodePayloadError::Encode)?,
            );
        }
        if !themes.is_empty() {
            document.insert(
                "themes".into(),
                serde_json::to_value(&themes).map_err(NodePayloadError::Encode)?,
            );
        }
        document.insert(
            "source".into(),
            serde_json::to_value(source).map_err(NodePayloadError::Encode)?,
        );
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
    ) -> BTreeMap<String, VariableDefinition> {
        let Some(variables) = self.doc.variables.as_ref().filter(|v| !v.is_empty()) else {
            return BTreeMap::new();
        };
        let mut names = BTreeSet::new();
        for root in roots {
            collect_variable_names(root, variables, &mut names);
        }
        names
            .into_iter()
            .filter_map(|name| variables.get(&name).map(|d| (name, d.clone())))
            .collect()
    }

    /// The full theme axes (in document order) the themed values of
    /// `variables` use.
    fn referenced_themes(
        &self,
        variables: &BTreeMap<String, VariableDefinition>,
    ) -> BTreeMap<String, Vec<String>> {
        let Some(themes) = self.doc.themes.as_ref() else {
            return BTreeMap::new();
        };
        used_theme_names(variables)
            .into_keys()
            .filter_map(|axis| themes.get(&axis).map(|names| (axis, names.clone())))
            .collect()
    }
}

/// `axis -> theme names` that the themed values of `variables` select.
pub(crate) fn used_theme_names(
    variables: &BTreeMap<String, VariableDefinition>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut used: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for definition in variables.values() {
        if let VariableValue::Themed(values) = &definition.value {
            for theme in values.iter().filter_map(|v| v.theme.as_ref()) {
                for (axis, name) in theme {
                    used.entry(axis.clone()).or_default().insert(name.clone());
                }
            }
        }
    }
    used
}

/// A cheap lower bound of the serialized size of `nodes`: a few bytes per
/// node plus the length of every image source. No serialization.
fn size_floor(nodes: &[PenNode]) -> usize {
    nodes
        .iter()
        .map(|node| {
            let own = match node {
                PenNode::Image(image) => image.src.len(),
                _ => 0,
            };
            // `{"type":"x","id":"y"}` is the smallest node.
            let children = node.children().map_or(0, |c| size_floor(c));
            own + 24 + children
        })
        .sum()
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
