//! A document copy that outlives the trial it was made for.
//!
//! `batch_design`, `execute` and root placement try a write on a copy of the
//! request's document and throw the copy away: on a ~200k-node file each
//! trial allocated, filled and freed over 500 MB. A [`SpareCopy`] keeps the
//! finished trial's document, and the next trial makes it equal to its own
//! starting document again: every top-level node is compared and only the
//! ones that differ are copied. Nothing is assumed about what the last trial
//! changed or which document it started from, so a spare is never stale; a
//! wrong guess only costs copies.
//!
//! Beside the document it keeps one thing a tool worked out about it (root
//! placement: the boards it measured), under the same rule: whoever uses it
//! compares it with the document at hand first.

use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;

use crate::document_copy::{copy_document, PARALLEL_ROOTS};
use crate::history_snapshot::strip_children;
use crate::pen_node_ext::PenNodeExt;
use crate::workers::on_workers;

/// One slot for a document nobody uses, shared by the states of one server
/// ([`crate::shared_state::SharedState::with_spare`]).
#[derive(Debug, Clone, Default)]
pub struct SpareCopy {
    doc: Arc<Mutex<Option<PenDocument>>>,
    aside: Arc<Mutex<Option<Box<dyn Any + Send>>>>,
}

impl SpareCopy {
    /// A copy of `doc`, made from the spare when there is one.
    pub(crate) fn copy_of(&self, doc: &PenDocument) -> PenDocument {
        match self.take() {
            Some(old) => make_equal(old, doc),
            None => copy_document(doc),
        }
    }

    /// Keep `doc` for the next trial.
    pub(crate) fn give_back(&self, doc: PenDocument) {
        let old = self.slot().replace(doc);
        // Freed after the lock is released.
        drop(old);
    }

    fn take(&self) -> Option<PenDocument> {
        self.slot().take()
    }

    /// Everything kept, for the caller to free.
    pub fn take_all(&self) -> Option<Box<dyn Any + Send>> {
        let (doc, aside) = (self.take(), self.aside().take());
        (doc.is_some() || aside.is_some()).then(|| Box::new((doc, aside)) as _)
    }

    fn slot(&self) -> MutexGuard<'_, Option<PenDocument>> {
        // Only whole documents are ever stored, so a panic elsewhere leaves
        // the slot usable.
        self.doc.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn aside(&self) -> MutexGuard<'_, Option<Box<dyn Any + Send>>> {
        self.aside.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `work` on the `T` the last call left aside, else on a new one,
    /// and keep it for the next. It is out of the slot meanwhile: a second
    /// caller starts from a new one, and a panic loses it.
    pub(crate) fn with_aside<T: Any + Send + Default, R>(
        &self,
        work: impl FnOnce(&mut T) -> R,
    ) -> R {
        let held = self.aside().take();
        let mut held = held
            .and_then(|held| held.downcast::<T>().ok())
            .unwrap_or_default();
        let result = work(&mut held);
        let old = self.aside().replace(held);
        // Freed after the lock is released.
        drop(old);
        result
    }
}

/// `doc.clone()`, moving every top-level node of `old` that already equals
/// its counterpart.
pub(crate) fn make_equal(old: PenDocument, doc: &PenDocument) -> PenDocument {
    let mut copy = strip_children(doc);
    let mut old_lists = vec![old.children];
    old_lists.extend(old.pages.into_iter().flatten().map(|page| page.children));
    let mut lists: Vec<&[PenNode]> = vec![&doc.children];
    lists.extend(doc.pages.iter().flatten().map(|page| &page.children[..]));
    old_lists.resize_with(lists.len(), Vec::new);

    // Which old node may stand for each wanted one.
    let mut pairs: Vec<(&PenNode, Option<PenNode>)> = Vec::new();
    for (wanted, old) in lists.iter().zip(old_lists) {
        pair_up(wanted, old, &mut pairs);
    }
    let mut nodes = on_workers(
        pairs.len() >= PARALLEL_ROOTS,
        pairs,
        |(wanted, old)| match old {
            Some(old) if old == *wanted => old,
            _ => wanted.clone(),
        },
    )
    .into_iter();
    copy.children = nodes.by_ref().take(doc.children.len()).collect();
    for (page, wanted) in copy.pages.iter_mut().flatten().zip(&lists[1..]) {
        page.children = nodes.by_ref().take(wanted.len()).collect();
    }
    copy
}

/// Pair each wanted node with the old one in its slot when the ids agree,
/// else with the first unused old one of that id (a root inserted in front
/// moves every slot by one).
fn pair_up<'a>(
    wanted: &'a [PenNode],
    old: Vec<PenNode>,
    pairs: &mut Vec<(&'a PenNode, Option<PenNode>)>,
) {
    let mut old: Vec<Option<PenNode>> = old.into_iter().map(Some).collect();
    let start = pairs.len();
    for (slot, node) in wanted.iter().enumerate() {
        let held = old
            .get_mut(slot)
            .and_then(|held| held.take_if(|held| held.id_str() == node.id_str()));
        pairs.push((node, held));
    }
    if pairs[start..].iter().all(|(_, held)| held.is_some()) {
        return;
    }
    let mut by_id: HashMap<String, Vec<PenNode>> = HashMap::new();
    for node in old.into_iter().rev().flatten() {
        by_id
            .entry(node.id_str().to_owned())
            .or_default()
            .push(node);
    }
    for (node, held) in &mut pairs[start..] {
        if held.is_none() {
            *held = by_id.get_mut(node.id_str()).and_then(Vec::pop);
        }
    }
}

#[cfg(test)]
#[path = "spare_copy_tests.rs"]
mod tests;
