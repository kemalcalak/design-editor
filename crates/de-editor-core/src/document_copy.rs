//! Deep copies of a large document on several cores.
//!
//! A live MCP call works on an owned document, and a tool that writes to it
//! copies it once more. One thread needs hundreds of milliseconds for a
//! ~200k-node file, nearly all of it allocating and copying nodes, which
//! splits cleanly at the top-level nodes.

use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;

use crate::history_snapshot::strip_children;
use crate::state::EditorState;

/// Below this many top-level nodes one thread copies as fast.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
const PARALLEL_ROOTS: usize = 64;
/// Copying is memory-bound: more threads mostly contend for the allocator.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
const MAX_WORKERS: usize = 8;
/// A copy, compare or drop recurses as deep as the node tree, so workers get
/// the stack the threads they stand in for have.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) const WORKER_STACK: usize = crate::nesting_depth::DOCUMENT_STACK_BYTES;

/// `doc.clone()`.
pub(crate) fn copy_document(doc: &PenDocument) -> PenDocument {
    let mut lists: Vec<Vec<&PenNode>> = vec![doc.children.iter().collect()];
    lists.extend(
        doc.pages
            .iter()
            .flatten()
            .map(|page| page.children.iter().collect()),
    );
    fill_document(strip_children(doc), &lists)
}

/// `skeleton` with copies of `lists` as its children: the root list first,
/// then one list per page.
pub(crate) fn fill_document(mut skeleton: PenDocument, lists: &[Vec<&PenNode>]) -> PenDocument {
    let mut copies = copy_lists(lists).into_iter();
    skeleton.children = copies.next().unwrap_or_default();
    for (page, nodes) in skeleton.pages.iter_mut().flatten().zip(copies) {
        page.children = nodes;
    }
    skeleton
}

/// Copies of `lists`, on several cores once there are enough nodes.
pub(crate) fn copy_lists(lists: &[Vec<&PenNode>]) -> Vec<Vec<PenNode>> {
    #[cfg(not(target_arch = "wasm32"))]
    if lists.iter().map(Vec::len).sum::<usize>() >= PARALLEL_ROOTS {
        return copy_on_workers(lists);
    }
    lists
        .iter()
        .map(|nodes| nodes.iter().map(|node| (*node).clone()).collect())
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn copy_on_workers(lists: &[Vec<&PenNode>]) -> Vec<Vec<PenNode>> {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let nodes: Vec<&PenNode> = lists.iter().flatten().copied().collect();
    let next = AtomicUsize::new(0);
    // Boards differ wildly in size, so workers pull one at a time.
    let work = || {
        let mut copied: Vec<(usize, PenNode)> = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(node) = nodes.get(at) else {
                return copied;
            };
            copied.push((at, (*node).clone()));
        }
    };
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(MAX_WORKERS);
    let mut slots: Vec<Option<PenNode>> = nodes.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        let helpers: Vec<_> = (1..workers)
            // A refused thread leaves its share to the others.
            .filter_map(|_| {
                std::thread::Builder::new()
                    .stack_size(WORKER_STACK)
                    .spawn_scoped(scope, work)
                    .ok()
            })
            .collect();
        let mut place = |copied: Vec<(usize, PenNode)>| {
            for (at, node) in copied {
                slots[at] = Some(node);
            }
        };
        place(work());
        for helper in helpers {
            match helper.join() {
                Ok(copied) => place(copied),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
    });
    let mut copies = slots
        .into_iter()
        .map(|slot| slot.expect("every node was copied"));
    lists
        .iter()
        .map(|nodes| copies.by_ref().take(nodes.len()).collect())
        .collect()
}

impl EditorState {
    /// `self.clone()` with the document copied by [`copy_document`].
    /// Written out field by field, so a new field cannot be missed.
    pub(crate) fn copy_on_workers(&self) -> Self {
        Self {
            doc: copy_document(&self.doc),
            selection: self.selection.clone(),
            tool: self.tool,
            viewport: self.viewport,
            history: self.history.clone(),
            revision: self.revision,
            saved_revision: self.saved_revision,
            revision_counter: self.revision_counter,
            document_generation: self.document_generation,
            history_push_count: self.history_push_count,
            write_run: self.write_run.clone(),
            clipboard: self.clipboard.clone(),
            clipboard_generation: self.clipboard_generation,
            ui: self.ui.clone(),
            editor_ui: self.editor_ui.clone(),
            chat: self.chat.clone(),
            codegen: self.codegen.clone(),
            components: self.components.clone(),
            ui_kits: self.ui_kits.clone(),
            theme_presets: self.theme_presets.clone(),
            theme_presets_dirty: self.theme_presets_dirty,
            app_state_owner: self.app_state_owner.clone(),
            instance_write_virtual_anchor: self.instance_write_virtual_anchor.clone(),
            script_regen: self.script_regen.clone(),
            image_thumbs: self.image_thumbs.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pen_node_ext::PenNodeExt;
    use crate::test_support::{frame, rect, state_with};

    #[test]
    fn a_copy_on_workers_equals_a_clone() {
        let roots = (0..PARALLEL_ROOTS + 5)
            .map(|i| {
                let leaf = rect(&format!("leaf{i}"), "Leaf", 0.0, 0.0, 1.0, 1.0);
                let children = (0..i % 4).map(|_| leaf.clone()).collect();
                frame(&format!("root{i}"), "Root", 0.0, 0.0, 9.0, 9.0, children)
            })
            .collect::<Vec<_>>();
        let mut state = state_with(roots);
        assert_eq!(state.copy_on_workers().doc, state.doc);
        // Pages, a few roots, and none at all.
        for keep in [PARALLEL_ROOTS + 5, 3, 0] {
            state.active_children_mut().truncate(keep);
            state.active_children_mut().reverse();
            state.commit_history();
            let copy = state.copy_on_workers();
            assert_eq!(copy.doc, state.doc);
            assert_eq!(copy.document_revision(), state.document_revision());
            assert_eq!(copy.history.past.len(), state.history.past.len());
        }
        assert!(state
            .active_children()
            .iter()
            .all(|node| !node.id_str().is_empty()));
    }
}
