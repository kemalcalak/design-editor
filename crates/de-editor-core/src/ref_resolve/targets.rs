//! Finding component targets without indexing the document.
//!
//! An edit expands the instances of the boards it changed. Those name a
//! handful of targets, so one id comparison per document node finds them;
//! hashing every node into an index first took longer than the expansion.

use super::{resolve_in_place, roots_have_refs, NodeLookup};
use crate::nesting_depth::MAX_NODE_DEPTH;
use crate::pen_node_ext::PenNodeExt;
use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};

/// The node each of `ids` names: the first in document order, pages before
/// the single-page root, like every component lookup.
pub fn first_nodes<'a>(doc: &'a PenDocument, ids: &HashSet<&str>) -> HashMap<&'a str, &'a PenNode> {
    /// `false` once every id is found.
    fn walk<'a>(
        nodes: &'a [PenNode],
        ids: &HashSet<&str>,
        found: &mut HashMap<&'a str, &'a PenNode>,
    ) -> bool {
        nodes.iter().all(|node| {
            let id = node.id_str();
            if ids.contains(id) {
                found.entry(id).or_insert(node);
            }
            found.len() < ids.len()
                && node
                    .children()
                    .is_none_or(|children| walk(children, ids, found))
        })
    }
    let mut found = HashMap::new();
    if !ids.is_empty() {
        let pages = doc.pages.iter().flatten().map(|page| &page.children);
        let _ = pages
            .chain(std::iter::once(&doc.children))
            .all(|nodes| walk(nodes, ids, &mut found));
    }
    found
}

fn collect_targets<'a>(node: &'a PenNode, out: &mut HashSet<&'a str>) {
    if let PenNode::Ref(reference) = node {
        out.insert(reference.target.as_str());
    }
    for child in node.children().into_iter().flatten() {
        collect_targets(child, out);
    }
}

impl<'a> NodeLookup<'a> {
    /// A lookup holding what expanding `roots` asks for: their instances'
    /// targets and the targets inside those. Anything else (an instance an
    /// override swaps in) takes the document index, built on first use.
    pub(super) fn for_roots(
        roots: impl IntoIterator<Item = &'a PenNode>,
        doc: &'a PenDocument,
    ) -> Self {
        let mut by_id = HashMap::new();
        let mut asked = HashSet::new();
        let mut wanted = HashSet::new();
        for root in roots {
            collect_targets(root, &mut wanted);
        }
        // Each round looks one level deeper than the one before, and nothing
        // below the nesting limit is expanded.
        for _ in 0..MAX_NODE_DEPTH {
            if wanted.is_empty() {
                break;
            }
            let found = first_nodes(doc, &wanted);
            asked.extend(wanted.drain());
            for node in found.values() {
                collect_targets(node, &mut wanted);
            }
            wanted.retain(|id| !asked.contains(id));
            by_id.extend(found);
        }
        Self {
            by_id,
            fallback_document: Some(doc),
            fallback_by_id: OnceCell::new(),
            asked: None,
        }
    }
}

/// Expands canvas roots one at a time and remembers every component it
/// looked up. An expanded root is a function of the authored root and of
/// those components alone, so a cache can tell when one is out of date.
pub struct RefExpander<'a> {
    lookup: NodeLookup<'a>,
}

impl<'a> RefExpander<'a> {
    /// An expander for `roots`; expanding another root works, only slower.
    pub fn new(roots: impl IntoIterator<Item = &'a PenNode>, doc: &'a PenDocument) -> Self {
        let mut lookup = NodeLookup::for_roots(roots, doc);
        lookup.asked = Some(RefCell::default());
        Self { lookup }
    }

    /// `root` with its instances expanded: one node, or none when the root
    /// is an instance without a component.
    pub fn expand(&self, root: &PenNode) -> Vec<PenNode> {
        let mut nodes = vec![root.clone()];
        resolve_in_place(&mut nodes, &self.lookup, &mut BTreeSet::new(), 1);
        nodes
    }

    /// Every component id looked up so far, and the node it named.
    pub fn looked_up(&self) -> Vec<(String, Option<&'a PenNode>)> {
        let asked = self.lookup.asked.as_ref().map(RefCell::borrow);
        asked
            .iter()
            .flat_map(|ids| ids.iter())
            .map(|id| (id.clone(), self.lookup.get(id)))
            .collect()
    }
}

/// Whether `root` holds a component instance.
pub fn root_has_refs(root: &PenNode) -> bool {
    roots_have_refs(std::slice::from_ref(root))
}

#[cfg(test)]
#[path = "targets_tests.rs"]
mod tests;
