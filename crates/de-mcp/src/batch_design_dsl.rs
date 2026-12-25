//! `batch_design` operations-DSL parsing: the `I(parent, node)` insert
//! program grammar, its forest assembly, and the shared line/char
//! scanners (`split_operations` / `find_top_level_char`) that the other
//! DSL consumers reuse.
//!
//! Split out of `batch_design.rs` to stay under the 800-line cap.

use std::collections::BTreeMap;

use de_editor_core::{NodeId, PenNodeExt};
use jian_ops_schema::node::PenNode;

use super::batch_design::{ensure_node_ids, normalize_node_shape};
use super::batch_design_dsl_error::InsertDslError;

struct ParsedInsert {
    binding: String,
    parent: ParentRef,
    node: PenNode,
}

enum ParentRef {
    Root,
    Ref(String),
}

#[derive(Debug)]
pub(crate) struct InsertForest {
    pub(crate) targets: InsertTargets,
    pub(crate) nodes: Vec<PenNode>,
    pub(crate) bindings: Vec<String>,
    /// Authored id → binding for bound nodes, whose authored id the binding
    /// stamp replaced, first-wins: an instance may name its master by it.
    pub(crate) authored_roots: BTreeMap<String, String>,
}

/// Where the top-level nodes of an insert forest go: the one existing parent
/// a program may name, or the page root (#534).
#[derive(Debug)]
pub(crate) struct InsertTargets {
    /// `NONE` when no line names an existing node.
    pub(crate) existing: NodeId,
    /// One entry per top-level node: its line named the page root.
    at_page_root: Vec<bool>,
}

impl InsertTargets {
    /// Whether the top-level node at `index` lands at the page root.
    pub(crate) fn is_page_root(&self, index: usize) -> bool {
        !self.existing.is_real() || self.at_page_root.get(index).copied().unwrap_or(false)
    }

    /// The forest split by destination, each part in program order. The
    /// existing parent comes first: a page-root insert may take the place of
    /// an empty root frame, which could be that very parent.
    pub(crate) fn split(&self, nodes: Vec<PenNode>) -> Vec<(NodeId, Vec<PenNode>)> {
        let mut inside = Vec::new();
        let mut at_root = Vec::new();
        for (index, node) in nodes.into_iter().enumerate() {
            if self.is_page_root(index) {
                at_root.push(node);
            } else {
                inside.push(node);
            }
        }
        [(self.existing.clone(), inside), (NodeId::NONE, at_root)]
            .into_iter()
            .filter(|(_, nodes)| !nodes.is_empty())
            .collect()
    }
}

pub(crate) fn parse_insert_operations(input: &str) -> Result<InsertForest, InsertDslError> {
    let lines = split_operations(input);
    if lines.is_empty() {
        return Err(InsertDslError::NoOperations);
    }
    let mut inserts = Vec::new();
    let mut binding_to_idx = BTreeMap::new();
    let mut tmp_id = 1usize;
    // Authored ids of bound nodes, which the binding stamp below replaces:
    // an instance naming its master by such an id must follow (#366).
    let mut authored_roots: BTreeMap<String, String> = BTreeMap::new();
    for (line_idx, line) in lines.iter().enumerate() {
        let (binding, parent, data) = parse_insert_operation(line, line_idx)?;
        if binding_to_idx.contains_key(&binding) {
            return Err(InsertDslError::DuplicateBinding(binding));
        }
        let mut value: serde_json::Value =
            serde_json::from_str(data).map_err(|e| InsertDslError::InvalidNodeJson {
                binding: binding.clone(),
                detail: e.to_string(),
            })?;
        normalize_node_shape(&mut value);
        if let Err(e) = super::batch_design::prepare_insert_payload(&mut value) {
            return Err(InsertDslError::InvalidPenNode {
                binding: binding.clone(),
                detail: e.to_string(),
            });
        }
        ensure_node_ids(&mut value, &mut tmp_id);
        let mut node: PenNode =
            serde_json::from_value(value).map_err(|e| InsertDslError::InvalidPenNode {
                binding: binding.clone(),
                detail: e.to_string(),
            })?;
        // Stamp the binding as the node's authored id so the post-insert remap
        // (which the `batch_design` tool simulates) can be traced back to its
        // binding for the TS `results:[{binding,nodeId}]` map. The host remaps
        // every id at apply, so this authored id is transient + harmless.
        let authored = node.id_str();
        if !authored.starts_with("__op_tmp_") && authored != binding {
            authored_roots
                .entry(authored.to_string())
                .or_insert_with(|| binding.clone());
        }
        node.base_mut().id = binding.clone();
        binding_to_idx.insert(binding.clone(), inserts.len());
        inserts.push(ParsedInsert {
            binding,
            parent,
            node,
        });
    }
    let bindings: Vec<String> = inserts.iter().map(|i| i.binding.clone()).collect();
    let (targets, nodes) = assemble_insert_forest(inserts, &binding_to_idx)?;
    Ok(InsertForest {
        targets,
        nodes,
        bindings,
        authored_roots,
    })
}

fn assemble_insert_forest(
    inserts: Vec<ParsedInsert>,
    binding_to_idx: &BTreeMap<String, usize>,
) -> Result<(InsertTargets, Vec<PenNode>), InsertDslError> {
    let mut children_by_parent = vec![Vec::<usize>::new(); inserts.len()];
    let mut roots = Vec::<usize>::new();
    let mut at_page_root = Vec::<bool>::new();
    let mut real_parent: Option<NodeId> = None;
    for (idx, item) in inserts.iter().enumerate() {
        match &item.parent {
            ParentRef::Root => {
                roots.push(idx);
                at_page_root.push(true);
            }
            ParentRef::Ref(raw) => {
                if let Some(parent_idx) = binding_to_idx.get(raw).copied() {
                    if parent_idx == idx {
                        return Err(InsertDslError::SelfParent(item.binding.clone()));
                    }
                    children_by_parent[parent_idx].push(idx);
                } else {
                    let parent_id = root_or_node_id(raw);
                    at_page_root.push(!parent_id.is_real());
                    if parent_id.is_real() {
                        match &real_parent {
                            Some(existing) if existing != &parent_id => {
                                return Err(InsertDslError::MultipleExistingParents);
                            }
                            None => real_parent = Some(parent_id),
                            _ => {}
                        }
                    }
                    roots.push(idx);
                }
            }
        }
    }
    if roots.is_empty() {
        return Err(InsertDslError::NoRootInsert);
    }
    let mut visit = vec![0u8; inserts.len()];
    let mut nodes = Vec::with_capacity(roots.len());
    for root in roots {
        nodes.push(build_tree(root, &inserts, &children_by_parent, &mut visit)?);
    }
    let targets = InsertTargets {
        existing: real_parent.unwrap_or(NodeId::NONE),
        at_page_root,
    };
    Ok((targets, nodes))
}

fn build_tree(
    idx: usize,
    inserts: &[ParsedInsert],
    children_by_parent: &[Vec<usize>],
    visit: &mut [u8],
) -> Result<PenNode, InsertDslError> {
    match visit[idx] {
        1 => return Err(InsertDslError::ParentCycle),
        2 => return Ok(inserts[idx].node.clone()),
        _ => {}
    }
    visit[idx] = 1;
    let mut node = inserts[idx].node.clone();
    if matches!(node, PenNode::Script(_)) && !children_by_parent[idx].is_empty() {
        return Err(InsertDslError::ScriptParent(inserts[idx].binding.clone()));
    }
    for child_idx in &children_by_parent[idx] {
        let child = build_tree(*child_idx, inserts, children_by_parent, visit)?;
        let Some(children) = node.children_mut_or_insert() else {
            return Err(InsertDslError::NotAContainer(inserts[idx].binding.clone()));
        };
        children.push(child);
    }
    visit[idx] = 2;
    Ok(node)
}

fn parse_insert_operation(
    line: &str,
    index: usize,
) -> Result<(String, ParentRef, &str), InsertDslError> {
    let trimmed = line.trim().trim_end_matches(';').trim();
    let (binding, call) = match find_top_level_char(trimmed, '=') {
        Some(eq) => {
            let binding = trimmed[..eq].trim();
            if !is_binding(binding) {
                return Err(InsertDslError::InvalidBinding(binding.to_string()));
            }
            (binding.to_string(), trimmed[eq + 1..].trim())
        }
        None => (format!("_auto_{index}_I"), trimmed),
    };
    if !call.starts_with("I(") || !call.ends_with(')') {
        return Err(InsertDslError::UnsupportedOperation(binding));
    }
    let body = &call[2..call.len() - 1];
    let Some(comma) = find_top_level_char(body, ',') else {
        return Err(InsertDslError::MissingArguments(binding));
    };
    let parent = parse_parent_ref(body[..comma].trim())?;
    let data = body[comma + 1..].trim();
    if data.is_empty() {
        return Err(InsertDslError::EmptyNodeJson(binding));
    }
    Ok((binding, parent, data))
}

/// Returns `true` when a physical line begins a new DSL operation —
/// `name=I(...)`, `I(...)`, `U(...)`, `D(...)`, `M(...)`, `C(...)`, `R(...)`,
/// `G(...)` (with an optional `binding =` prefix). Continuation lines of a
/// pretty-printed JSON body (`"key": value,`) never match, so they accumulate
/// onto the current operation.
fn line_starts_operation(line: &str) -> bool {
    let mut s = line.trim_start();
    if let Some(eq) = s.find('=') {
        let head = s[..eq].trim();
        if !head.is_empty() && head.chars().all(|c| c.is_alphanumeric() || c == '_') {
            s = s[eq + 1..].trim_start();
        }
    }
    let mut chars = s.chars();
    match chars.next() {
        Some('I' | 'C' | 'R' | 'M' | 'G' | 'U' | 'D') => {
            chars.as_str().trim_start().starts_with('(')
        }
        _ => false,
    }
}

/// Split a DSL program into one string per operation. Grouping is by the
/// physical-line operation-start grammar (`line_starts_operation`) rather than
/// a quote/bracket state machine: a weak model that emits an unbalanced quote
/// (e.g. `"fontWeight":"700,"fill"` — `fill` ends up unquoted, an odd number of
/// quotes) used to leak the open-string state across the newline and SWALLOW
/// every following operation into one malformed blob. Anchoring boundaries to
/// the next operation-start line keeps a stray quote contained to its own line
/// (where `parse_json_arg`'s lenient repair can still recover it), and
/// continuation lines of a multi-line JSON body still accumulate correctly.
/// Net bracket delta of a line — `([{` are +1, `)]}` are −1. Strings are NOT
/// tracked on purpose: a weak model's stray quote must not be able to hide a
/// bracket and leak the "open" state across newlines (the bug this guards).
/// A bracket inside a string value is rare and the operation-start guard in
/// `split_operations` recovers it.
fn bracket_delta(line: &str) -> i32 {
    line.chars().fold(0, |d, c| match c {
        '(' | '[' | '{' => d + 1,
        ')' | ']' | '}' => d - 1,
        _ => d,
    })
}

pub(crate) fn split_operations(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut depth = 0i32;
    let flush = |buf: &mut String, out: &mut Vec<String>| {
        let line = buf.trim();
        if !line.is_empty() && !line.starts_with("//") {
            out.push(line.to_string());
        }
        buf.clear();
    };
    for line in raw.split('\n') {
        // A new operation-start line always begins a fresh operation, even if
        // the previous buffer's bracket count looked unbalanced (a stray quote
        // or a bracket inside a string value can throw the count off).
        if line_starts_operation(line) && !buf.trim().is_empty() {
            flush(&mut buf, &mut out);
            depth = 0;
        }
        if buf.is_empty() {
            let t = line.trim();
            if t.is_empty() || t.starts_with("//") {
                continue;
            }
        }
        if !buf.is_empty() {
            buf.push('\n');
        }
        buf.push_str(line);
        depth += bracket_delta(line);
        // Brackets balanced → the operation is complete (a multi-line JSON
        // body keeps depth > 0 until its closing `})` line).
        if depth <= 0 {
            flush(&mut buf, &mut out);
            depth = 0;
        }
    }
    flush(&mut buf, &mut out);
    out
}

pub(crate) fn find_top_level_char(s: &str, target: char) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_string: Option<char> = None;
    let mut escape = false;
    for (idx, ch) in s.char_indices() {
        if escape {
            escape = false;
            continue;
        }
        if in_string.is_some() && ch == '\\' {
            escape = true;
            continue;
        }
        if let Some(quote) = in_string {
            if ch == quote {
                in_string = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_string = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ if ch == target && depth == 0 => return Some(idx),
            _ => {}
        }
    }
    None
}

fn parse_parent_ref(raw: &str) -> Result<ParentRef, InsertDslError> {
    let raw = raw.trim();
    if matches!(raw, "null" | "undefined" | "\"\"" | "''" | "0" | "\"0\"") {
        return Ok(ParentRef::Root);
    }
    if raw.starts_with('"') {
        return serde_json::from_str::<String>(raw)
            .map(ParentRef::Ref)
            .map_err(|e| InsertDslError::InvalidQuotedParentRef(e.to_string()));
    }
    if raw.starts_with('\'') && raw.ends_with('\'') && raw.len() >= 2 {
        return Ok(ParentRef::Ref(raw[1..raw.len() - 1].to_string()));
    }
    if raw.is_empty() {
        return Ok(ParentRef::Root);
    }
    Ok(ParentRef::Ref(raw.to_string()))
}

fn root_or_node_id(raw: &str) -> NodeId {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "0" {
        NodeId::NONE
    } else {
        NodeId::new(trimmed)
    }
}

fn is_binding(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}
