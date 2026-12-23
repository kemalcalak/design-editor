//! Which part of the active page a write (or a whole design-agent run)
//! created or changed.
//!
//! The post-write repairs and the loop finalizer tidy AI-generated designs.
//! Run over the whole page they also rewrite designs a person made or
//! imported (#107, #116), so callers capture a [`WriteBaseline`] before they
//! write and repair only the [`WriteScope`] the write produced.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hasher;
use std::sync::Arc;

use jian_ops_schema::node::PenNode;

use crate::history_snapshot::SharedDoc;
use crate::{EditorState, PenNodeExt};

/// What the active page looked like before a write.
#[derive(Debug, Clone)]
pub struct WriteBaseline {
    page: Option<String>,
    nodes: BaselineNodes,
}

/// Fingerprints per id; a list because a document may repeat an id.
type Fingerprints = HashMap<String, Vec<u64>>;

#[derive(Debug, Clone)]
enum BaselineNodes {
    /// The fingerprint of every node on the page (its own fields, children
    /// excluded): small, for a baseline kept over a whole agent run.
    Fingerprints(Fingerprints),
    /// The page's roots themselves, shared with a snapshot that holds them
    /// anyway: nothing is fingerprinted until the write is known, and then
    /// only the roots it changed. For a baseline around one write.
    Roots(Vec<Arc<PenNode>>),
}

/// The part of the active page one write created or changed.
#[derive(Debug, Default)]
pub struct WriteScope {
    /// Top-level roots the write created, in page order.
    pub new_roots: Vec<String>,
    /// Pre-existing roots the write inserted new nodes into, in page order.
    pub extended_roots: Vec<String>,
    /// Every node that is new or whose own fields changed.
    pub touched: HashSet<String>,
}

impl WriteScope {
    /// True for a root the write created.
    pub fn is_new_root(&self, id: &str) -> bool {
        self.new_roots.iter().any(|root| root == id)
    }

    /// True for a root the write created or inserted nodes into.
    pub fn is_new_or_extended_root(&self, id: &str) -> bool {
        self.is_new_root(id) || self.extended_roots.iter().any(|root| root == id)
    }
}

impl WriteBaseline {
    pub fn capture(state: &EditorState) -> Self {
        let mut fingerprints = Fingerprints::new();
        for root in state.active_children() {
            add_fingerprints(root, &mut fingerprints);
        }
        Self {
            page: active_page_id(state),
            nodes: BaselineNodes::Fingerprints(fingerprints),
        }
    }

    /// [`Self::capture`] for one write, sharing the page's unchanged roots
    /// with `shared` (a request snapshot) or else the newest undo step. Same
    /// scopes, without serializing the page twice per write.
    pub fn capture_shared(state: &EditorState, shared: Option<&SharedDoc>) -> Self {
        let shared = shared.or_else(|| state.history.past.back().map(|step| &step.doc));
        Self {
            page: active_page_id(state),
            nodes: BaselineNodes::Roots(SharedDoc::share_active_roots(state, shared)),
        }
    }

    /// Diff the active page after the write against this baseline. A write
    /// that switched the active page (`set_active_page`, `add_page`, …) did
    /// not create the roots it now shows, so its scope is empty.
    pub fn scope_after(&self, state: &EditorState) -> WriteScope {
        let mut scope = WriteScope::default();
        if active_page_id(state) != self.page {
            return scope;
        }
        let (changed, before): (Vec<&PenNode>, Cow<Fingerprints>) = match &self.nodes {
            BaselineNodes::Fingerprints(all) => {
                (state.active_children().iter().collect(), Cow::Borrowed(all))
            }
            BaselineNodes::Roots(roots) => {
                let changed = changed_roots(roots, state.active_children());
                let before = fingerprints_near(roots, &changed);
                (changed, Cow::Owned(before))
            }
        };
        for root in changed {
            let root_id = root.id_str();
            // Absent from the whole page before, not just from its top level:
            // a frame ungrouped or moved up to the root was not created.
            let root_is_new = !before.contains_key(root_id);
            let mut gained_nodes = false;
            for (id, fingerprint) in node_fingerprints(root) {
                match before.get(&id) {
                    None => {
                        gained_nodes = true;
                        scope.touched.insert(id);
                    }
                    Some(seen) if !seen.contains(&fingerprint) => {
                        scope.touched.insert(id);
                    }
                    Some(_) => {}
                }
            }
            if root_is_new {
                scope.new_roots.push(root_id.to_string());
            } else if gained_nodes {
                scope.extended_roots.push(root_id.to_string());
            }
        }
        scope
    }

    /// The top-level roots created since this baseline: the
    /// [`WriteScope::new_roots`] of [`Self::scope_after`], without
    /// fingerprinting the page again.
    pub fn new_roots_after(&self, state: &EditorState) -> BTreeSet<String> {
        if active_page_id(state) != self.page {
            return BTreeSet::new();
        }
        let known: HashSet<&str> = match &self.nodes {
            BaselineNodes::Fingerprints(all) => all.keys().map(String::as_str).collect(),
            BaselineNodes::Roots(roots) => {
                let mut ids = HashSet::new();
                for root in roots {
                    for_each_id(root, &mut |id| {
                        ids.insert(id);
                    });
                }
                ids
            }
        };
        state
            .active_children()
            .iter()
            .map(PenNodeExt::id_str)
            .filter(|id| !known.contains(*id))
            .map(str::to_string)
            .collect()
    }
}

/// The roots of `current` that differ from every root of `before` with the
/// same id. The others contribute nothing to a scope: all their nodes were
/// on the page before, with the same fields.
fn changed_roots<'a>(before: &[Arc<PenNode>], current: &'a [PenNode]) -> Vec<&'a PenNode> {
    let mut by_id: Option<HashMap<&str, &Arc<PenNode>>> = None;
    current
        .iter()
        .enumerate()
        .filter(|(slot, root)| {
            if before.get(*slot).is_some_and(|old| old.as_ref() == *root) {
                return false;
            }
            let by_id =
                by_id.get_or_insert_with(|| before.iter().map(|old| (old.id_str(), old)).collect());
            by_id
                .get(root.id_str())
                .is_none_or(|old| old.as_ref() != *root)
        })
        .map(|(_, root)| root)
        .collect()
}

/// The fingerprints of every `before` node whose id is used in `changed`
/// (and of the rest of the roots holding them).
fn fingerprints_near(before: &[Arc<PenNode>], changed: &[&PenNode]) -> Fingerprints {
    let mut wanted = HashSet::new();
    for root in changed {
        for_each_id(root, &mut |id| {
            wanted.insert(id);
        });
    }
    let mut fingerprints = Fingerprints::new();
    for root in before {
        let mut holds_wanted = false;
        for_each_id(root, &mut |id| holds_wanted |= wanted.contains(id));
        if holds_wanted {
            add_fingerprints(root, &mut fingerprints);
        }
    }
    fingerprints
}

fn for_each_id<'a>(node: &'a PenNode, visit: &mut dyn FnMut(&'a str)) {
    visit(node.id_str());
    for child in node.children().into_iter().flatten() {
        for_each_id(child, visit);
    }
}

fn add_fingerprints(root: &PenNode, out: &mut Fingerprints) {
    for (id, fingerprint) in node_fingerprints(root) {
        out.entry(id).or_default().push(fingerprint);
    }
}

/// Id of the page `active_children` reads, or `None` for a page-less
/// document (its single implicit page cannot change).
fn active_page_id(state: &EditorState) -> Option<String> {
    let pages = state.doc.pages.as_ref().filter(|pages| !pages.is_empty())?;
    let index = state.ui.active_page_index.min(pages.len() - 1);
    Some(pages[index].id.clone())
}

/// `(id, fingerprint)` for `root` and every descendant. The fingerprint
/// hashes the node's serialized fields minus `children`, so a node counts as
/// changed only when its own fields change, not when a descendant does.
fn node_fingerprints(root: &PenNode) -> Vec<(String, u64)> {
    /// Feeds serialized JSON straight into the hasher, so no field is
    /// rendered to an intermediate string.
    struct HashWriter<'a>(&'a mut std::collections::hash_map::DefaultHasher);

    impl std::io::Write for HashWriter<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.write(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn walk(value: &serde_json::Value, out: &mut Vec<(String, u64)>) {
        let Some(object) = value.as_object() else {
            return;
        };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for (key, field) in object {
            if key != "children" {
                hasher.write(key.as_bytes());
                let _ = serde_json::to_writer(HashWriter(&mut hasher), field);
            }
        }
        if let Some(id) = object.get("id").and_then(serde_json::Value::as_str) {
            out.push((id.to_string(), hasher.finish()));
        }
        if let Some(children) = object.get("children").and_then(serde_json::Value::as_array) {
            for child in children {
                walk(child, out);
            }
        }
    }
    let mut out = Vec::new();
    if let Ok(value) = serde_json::to_value(root) {
        walk(&value, &mut out);
    }
    out
}

#[cfg(test)]
#[path = "write_scope_tests.rs"]
mod tests;
