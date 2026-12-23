//! Putting a snapshot back over the live document it is a neighbour of.
//!
//! Undo and redo capture the live document first, anchored on the snapshot
//! they are about to restore. That capture already says which top-level
//! subtrees are equal on both sides: they share one `Arc`. Those subtrees
//! are moved out of the live document instead of being cloned from the
//! snapshot, so a step costs what changed and not the whole document.

use super::SharedDoc;
use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;
use std::collections::HashMap;
use std::sync::Arc;

impl SharedDoc {
    /// [`materialize`](SharedDoc::materialize), reusing the nodes of `live`
    /// where `live_shared` holds the same `Arc` as `self`.
    ///
    /// `live_shared` must be the capture of exactly this `live`.
    pub(crate) fn materialize_reusing(
        &self,
        live: PenDocument,
        live_shared: &SharedDoc,
    ) -> PenDocument {
        let mut pool = LiveNodes::new(live, live_shared);
        let mut doc = self.skeleton.clone();
        doc.children = pool.restore_list(0, &self.root_children);
        for (index, (page, shared)) in doc
            .pages
            .iter_mut()
            .flatten()
            .zip(&self.page_children)
            .enumerate()
        {
            page.children = pool.restore_list(index + 1, shared);
        }
        doc
    }
}

/// One list's live nodes and the capture of each, slot by slot.
type LiveList<'a> = (Vec<Option<PenNode>>, &'a [Arc<PenNode>]);

/// The live document's top-level nodes, each until it is taken, next to
/// the capture that names them. List 0 is the single-page root, list
/// `i + 1` is page `i`.
struct LiveNodes<'a> {
    lists: Vec<LiveList<'a>>,
    /// Where each captured `Arc` sits, built when a node is not in its
    /// old slot.
    slots: Option<HashMap<*const PenNode, (usize, usize)>>,
}

impl<'a> LiveNodes<'a> {
    fn new(live: PenDocument, shared: &'a SharedDoc) -> Self {
        let own = |nodes: Vec<PenNode>| nodes.into_iter().map(Some).collect::<Vec<_>>();
        let mut lists = vec![(own(live.children), shared.root_children.as_slice())];
        for (page, nodes) in live.pages.into_iter().flatten().zip(&shared.page_children) {
            lists.push((own(page.children), nodes.as_slice()));
        }
        Self { lists, slots: None }
    }

    fn restore_list(&mut self, list: usize, wanted: &[Arc<PenNode>]) -> Vec<PenNode> {
        wanted
            .iter()
            .enumerate()
            .map(|(slot, node)| {
                self.take(list, slot, node)
                    .unwrap_or_else(|| node.as_ref().clone())
            })
            .collect()
    }

    /// The live node captured as `wanted`, unless it was changed or an
    /// equal duplicate already took it.
    fn take(&mut self, list: usize, slot: usize, wanted: &Arc<PenNode>) -> Option<PenNode> {
        let in_place = self
            .lists
            .get(list)
            .and_then(|(_, shared)| shared.get(slot))
            .is_some_and(|shared| Arc::ptr_eq(shared, wanted));
        let (list, slot) = if in_place {
            (list, slot)
        } else {
            let lists = &self.lists;
            let slots = self.slots.get_or_insert_with(|| {
                let mut slots = HashMap::new();
                for (l, (_, shared)) in lists.iter().enumerate() {
                    for (s, node) in shared.iter().enumerate() {
                        slots.insert(Arc::as_ptr(node), (l, s));
                    }
                }
                slots
            });
            *slots.get(&Arc::as_ptr(wanted))?
        };
        self.lists.get_mut(list)?.0.get_mut(slot)?.take()
    }
}

#[cfg(test)]
#[path = "restore_tests.rs"]
mod tests;
