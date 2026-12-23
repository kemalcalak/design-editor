//! Which page roots lay out differently after an edit.
//!
//! Page roots are laid out one by one, so an edit inside one board leaves the
//! boxes of every other board alone, except the ones that read it: an
//! instance of a component the board holds, or a board repeating one of its
//! ids. A consumer that compares two layouts of a large document can then lay
//! out the affected roots instead of every page twice.
//!
//! [`affected_roots`] answers `None` whenever the two states differ in
//! something every root may read (variables, themes, document state, …); the
//! caller then lays out everything, as before.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use jian_ops_schema::node::PenNode;

use crate::history_snapshot::document_without_pages;
use crate::pen_node_ext::PenNodeExt;
use crate::request_snapshot_pages::for_each_ref_target;
use crate::state::EditorState;

/// The affected roots of one page of the later state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AffectedPage {
    /// Index of the page in the later state.
    pub page_index: usize,
    /// Ids of its affected roots, in page order.
    pub roots: HashSet<String>,
}

/// The roots of `after` whose layout may differ from `before`, by page
/// (pages without one are left out); `None` when any root may.
pub fn affected_roots(before: &EditorState, after: &EditorState) -> Option<Vec<AffectedPage>> {
    if !same_surroundings(before, after) {
        return None;
    }
    let before_pages = page_roots(before)?;
    let after_pages = page_roots(after)?;
    let mut before_by_id = HashMap::new();
    for (id, roots) in &before_pages {
        // Two pages with one id cannot be told apart.
        if before_by_id.insert(*id, *roots).is_some() {
            return None;
        }
    }
    let mut dirty: HashSet<&str> = HashSet::new();
    let before_vars = &before.ui.variables;
    let after_vars = &after.ui.variables;
    for (old, new) in [
        (&before_vars.fill_refs, &after_vars.fill_refs),
        (&before_vars.stroke_refs, &after_vars.stroke_refs),
    ] {
        dirty.extend(
            old.iter()
                .filter(|(k, v)| new.get(*k) != Some(*v))
                .map(|(k, _)| k.as_str()),
        );
        dirty.extend(
            new.iter()
                .filter(|(k, v)| old.get(*k) != Some(*v))
                .map(|(k, _)| k.as_str()),
        );
    }

    // Changed roots first: their ids, as they were and as they are.
    let pairs: Vec<RootLists> = after_pages
        .iter()
        .map(|(id, roots)| (before_by_id.remove(id).unwrap_or_default(), *roots))
        .collect();
    let mut affected: Vec<Vec<bool>> = Vec::with_capacity(pairs.len());
    for ((old, new), same_slot) in pairs.iter().zip(unchanged_slots(&pairs)) {
        // Every root that is not equal to the one in its slot counts, on
        // both sides: a reorder lays out a few boards too many, never too few.
        for list in [old, new] {
            for (slot, root) in list.iter().enumerate() {
                if !same_slot.get(slot).copied().unwrap_or(false) {
                    collect_ids(root, &mut dirty);
                }
            }
        }
        affected.push(same_slot.iter().map(|same| !same).collect());
    }
    // What a removed page held.
    for roots in before_by_id.values() {
        for root in *roots {
            collect_ids(root, &mut dirty);
        }
    }

    // Then every root that reads a dirty id, until nothing new turns up: an
    // instance may sit inside another component.
    let mut grew = !dirty.is_empty();
    while grew {
        grew = false;
        for ((_, roots), affected) in after_pages.iter().zip(&mut affected) {
            for (root, affected) in roots.iter().zip(affected) {
                if !*affected && reads_any(root, &dirty) {
                    *affected = true;
                    collect_ids(root, &mut dirty);
                    grew = true;
                }
            }
        }
    }

    let mut out = Vec::new();
    for (page_index, ((_, roots), affected)) in after_pages.iter().zip(affected).enumerate() {
        let ids: HashSet<String> = roots
            .iter()
            .zip(&affected)
            .filter(|(_, affected)| **affected)
            .map(|(root, _)| root.id_str().to_string())
            .collect();
        if !ids.is_empty() {
            out.push(AffectedPage {
                page_index,
                roots: ids,
            });
        }
    }
    Some(out)
}

/// One page's roots in the earlier and in the later state.
type RootLists<'a> = (&'a [PenNode], &'a [PenNode]);

/// From this many roots on, comparing them outweighs starting threads.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
const PARALLEL_ROOTS: usize = 256;
/// The compare is memory-bound; more threads mostly add start-up cost.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
const MAX_WORKERS: usize = 8;

/// Per page, whether each later root equals the earlier root in its slot.
fn unchanged_slots(pairs: &[RootLists]) -> Vec<Vec<bool>> {
    let slots: Vec<(usize, usize)> = pairs
        .iter()
        .enumerate()
        .flat_map(|(page, (_, new))| (0..new.len()).map(move |slot| (page, slot)))
        .collect();
    let same: Vec<AtomicBool> = slots.iter().map(|_| AtomicBool::new(false)).collect();
    let next = AtomicUsize::new(0);
    let work = || loop {
        let at = next.fetch_add(1, Ordering::Relaxed);
        let Some(&(page, slot)) = slots.get(at) else {
            break;
        };
        let (old, new) = pairs[page];
        let equal = old.get(slot).is_some_and(|old| *old == new[slot]);
        same[at].store(equal, Ordering::Relaxed);
    };
    #[cfg(not(target_arch = "wasm32"))]
    if slots.len() >= PARALLEL_ROOTS {
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
        std::thread::scope(|scope| {
            for _ in 1..workers.min(MAX_WORKERS) {
                // A refused thread leaves its share to the others.
                let _ = std::thread::Builder::new()
                    .stack_size(crate::document_copy::WORKER_STACK)
                    .spawn_scoped(scope, work);
            }
            work();
        });
    }
    work();
    let mut same = same.into_iter().map(AtomicBool::into_inner);
    pairs
        .iter()
        .map(|(_, new)| same.by_ref().take(new.len()).collect())
        .collect()
}

/// Everything a layout reads besides page content.
fn same_surroundings(before: &EditorState, after: &EditorState) -> bool {
    before.ui.variables.active_theme == after.ui.variables.active_theme
        && before.editor_ui.preserve_authored_geometry == after.editor_ui.preserve_authored_geometry
        && document_without_pages(&before.doc) == document_without_pages(&after.doc)
}

/// `(page id, roots)` in page order; a document without pages is one page.
/// `None` for the empty page list, which lays out nothing.
fn page_roots(state: &EditorState) -> Option<Vec<(&str, &[PenNode])>> {
    match state.doc.pages.as_deref() {
        None => Some(vec![("", state.doc.children.as_slice())]),
        // Root children next to pages are not laid out but can be masters.
        Some(pages) if !pages.is_empty() && state.doc.children.is_empty() => Some(
            pages
                .iter()
                .map(|page| (page.id.as_str(), page.children.as_slice()))
                .collect(),
        ),
        Some(_) => None,
    }
}

fn collect_ids<'a>(node: &'a PenNode, out: &mut HashSet<&'a str>) {
    out.insert(node.id_str());
    for child in node.children().into_iter().flatten() {
        collect_ids(child, out);
    }
}

/// Whether `node`'s subtree holds an id in `ids` or an instance that may
/// resolve against one.
fn reads_any(node: &PenNode, ids: &HashSet<&str>) -> bool {
    if ids.contains(node.id_str()) {
        return true;
    }
    let mut hit = false;
    for_each_ref_target(node, &mut |target| hit |= ids.contains(target));
    hit || node
        .children()
        .into_iter()
        .flatten()
        .any(|child| reads_any(child, ids))
}

#[cfg(test)]
#[path = "root_diff_tests.rs"]
mod tests;
