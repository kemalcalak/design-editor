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
use crate::workers::on_workers;

/// Below this many top-level nodes one thread copies as fast.
pub(crate) const PARALLEL_ROOTS: usize = 64;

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
    let nodes: Vec<&PenNode> = lists.iter().flatten().copied().collect();
    let mut copies = on_workers(nodes.len() >= PARALLEL_ROOTS, nodes, PenNode::clone).into_iter();
    lists
        .iter()
        .map(|nodes| copies.by_ref().take(nodes.len()).collect())
        .collect()
}

impl EditorState {
    /// `self.clone()` with the document copied by [`copy_document`].
    pub(crate) fn copy_on_workers(&self) -> Self {
        self.copy_with(copy_document(&self.doc))
    }

    /// `self.clone()` around `doc`, a copy of its document somebody else
    /// made. Written out field by field, so a new field cannot be missed.
    pub(crate) fn copy_with(&self, doc: PenDocument) -> Self {
        Self {
            doc,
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
            instance_uses: self.instance_uses.clone(),
            nesting_refused: self.nesting_refused,
            clipboard: self.clipboard.clone(),
            clipboard_cut: self.clipboard_cut.clone(),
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
