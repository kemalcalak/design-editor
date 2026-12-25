//! Undo / redo stacks for the editor.
//!
//! Models `design-editor-shell-core::document`'s `History` +
//! `DocumentSnapshot` pair, retargeted onto the canonical document
//! model: a snapshot is a deep copy of the editable subset —
//! `PenDocument` (which now carries the node tree, pages, variables
//! and themes) plus the selection and active-page index.
//!
//! In shell-core the snapshot had a separate `var_table` field because
//! variables lived outside the node model; here they are part of
//! `PenDocument`, so cloning the document captures them automatically
//! (spec §5.2 — single canonical document model, no second table).
//!
//! Mutators push onto `past` BEFORE a transactional edit; this task is
//! types-only (Task 4.5 ports the mutator `impl`s).

use crate::history_snapshot::{SharedComponents, SharedDoc};
use crate::node_id::NodeId;
use crate::selection::SelectionState;
use crate::state::EditorState;
use std::collections::{HashMap, VecDeque};

/// Largest number of undo entries kept. Past this the oldest entry is
/// dropped (`VecDeque::pop_front`) — matches shell-core's cap.
pub const HISTORY_CAP: usize = 100;

/// Snapshot of the editor state covered by undo / redo.
///
/// Holds a **structurally-shared** view of the canonical document
/// ([`SharedDoc`] — top-level nodes shared by `Arc` across adjacent
/// snapshots) and the component prototypes ([`SharedComponents`]) plus
/// the transient registries whose behavior depends on document edits.
/// A variable-table edit can therefore be undone the same way a node
/// edit can, and component promotion stays in sync with the persisted
/// `reusable` flag. See [`crate::history_snapshot`] for the sharing +
/// copy-on-write rules; snapshots materialize back to an owned
/// `PenDocument` on every restore.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorSnapshot {
    /// The canonical document at snapshot time, shared at top-level-node
    /// granularity.
    pub doc: SharedDoc,
    /// Selection at snapshot time.
    pub selection: SelectionState,
    /// Active page index at snapshot time.
    pub active_page_index: usize,
    /// Runtime component registry mirrored from reusable document nodes
    /// and explicit component commands, shared by `Arc` per prototype.
    pub components: SharedComponents,
    /// `MergeAppState` ownership map (`key → owning plan_idx`) at
    /// snapshot time. Must travel with the snapshot: doc.state is
    /// restored on undo / batch rollback, so ownership left behind
    /// would mark keys as generation-owned that the restored document
    /// no longer carries — later merges would be silently skipped or
    /// mis-resolved against a stale owner.
    pub app_state_owner: std::collections::BTreeMap<String, usize>,
    /// Primary fill-variable cache at snapshot time. The cache is
    /// document-derived but must round-trip with undo when an edit changes
    /// which authored fill occupies index 0.
    pub fill_refs: HashMap<NodeId, String>,
    /// Stroke-variable companion to [`Self::fill_refs`]. Keeping both caches
    /// together prevents a history restore from producing asymmetric token
    /// resolution state.
    pub stroke_refs: HashMap<NodeId, String>,
    /// Whether the current document must keep its authored coordinates instead
    /// of running flex layout. Layout mutations can clear this document-level
    /// latch, so undo / redo must restore it alongside the document snapshot.
    pub preserve_authored_geometry: bool,
    /// Kit masters installed under fresh ids (#365). An undo or a rolled-back
    /// batch that removes a master must forget it too, or a later id reuse
    /// would make the record name another component.
    pub kit_masters: std::collections::BTreeMap<String, String>,
    /// Document revision at snapshot time. Restoring it lets undo back
    /// to a saved snapshot clear the dirty marker naturally.
    pub revision: u64,
}

/// Editor undo / redo stacks. `VecDeque` so the over-cap eviction is an
/// O(1) `pop_front` rather than an O(n) `Vec::remove(0)`.
#[derive(Debug, Clone, Default)]
pub struct History {
    pub past: VecDeque<EditorSnapshot>,
    pub future: VecDeque<EditorSnapshot>,
    /// What the first step shares unchanged nodes with while both stacks
    /// are empty: the live MCP server sets the document of the snapshot it
    /// last handed out around a write, so that step is not a second full
    /// copy of the document next to it.
    pub(crate) sharing_hint: Option<SharedDoc>,
}

/// The undo step a running gesture committed when it began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryStep {
    pushes: u64,
    depth: usize,
}

impl History {
    /// An empty history — no undo, no redo.
    pub fn new() -> Self {
        Self::default()
    }

    /// True when there is at least one undo entry.
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    /// True when there is at least one redo entry.
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
}

impl EditorState {
    /// Snapshot the editor's undoable state without pushing it.
    ///
    /// The snapshot covers the document, selection, active page, component
    /// registry, and transient variable-reference caches. View-only UI state
    /// such as collapsed layers is intentionally excluded.
    pub fn snapshot_for_history(&self) -> EditorSnapshot {
        // After an undo, the redo back is the state we came from and therefore
        // the closest sharing anchor. Normal forward editing falls through to
        // the previous undo entry.
        let anchor = self
            .history
            .future
            .back()
            .or_else(|| self.history.past.back());
        self.snapshot_for_history_with_anchor(anchor)
    }

    /// [`snapshot_for_history`](Self::snapshot_for_history) with an explicit
    /// adjacent snapshot whose unchanged top-level subtrees may be shared.
    pub fn snapshot_for_history_with_anchor(
        &self,
        anchor: Option<&EditorSnapshot>,
    ) -> EditorSnapshot {
        let shared = anchor
            .map(|snapshot| &snapshot.doc)
            .or(self.history.sharing_hint.as_ref());
        EditorSnapshot {
            // Every undoable edit runs this on the UI thread; on a large
            // document the compare pass is most of the edit.
            doc: SharedDoc::capture_parallel(&self.doc, shared),
            selection: self.selection.clone(),
            active_page_index: self.ui.active_page_index,
            components: SharedComponents::capture(
                &self.components,
                anchor.map(|snapshot| &snapshot.components),
            ),
            app_state_owner: self.app_state_owner.clone(),
            fill_refs: self.ui.variables.fill_refs.clone(),
            stroke_refs: self.ui.variables.stroke_refs.clone(),
            preserve_authored_geometry: self.editor_ui.preserve_authored_geometry,
            kit_masters: self.editor_ui.kit_masters.clone(),
            revision: self.revision,
        }
    }

    /// Run `write` with `shared` as what a first undo step shares its nodes
    /// with (see [`History::sharing_hint`]).
    pub fn with_history_sharing<T>(
        &mut self,
        shared: Option<SharedDoc>,
        write: impl FnOnce(&mut Self) -> T,
    ) -> T {
        self.history.sharing_hint = shared;
        let out = write(self);
        self.history.sharing_hint = None;
        out
    }

    /// Push a snapshot onto the undo stack, clear redo, and enforce the cap.
    pub fn history_push_past(&mut self, snapshot: EditorSnapshot) {
        self.history_push_count = self.history_push_count.saturating_add(1);
        self.history.past.push_back(snapshot);
        if self.history.past.len() > HISTORY_CAP {
            self.history.past.pop_front();
        }
        self.history.future.clear();
        self.mark_document_changed();
    }

    /// Push the current state before a transactional edit.
    pub fn commit_history(&mut self) {
        let snapshot = self.snapshot_for_history();
        self.history_push_past(snapshot);
    }

    /// [`Self::commit_history`] at the start of a gesture that may turn out
    /// to be refused when it ends ([`Self::drop_history_step`]).
    pub fn commit_history_step(&mut self) -> HistoryStep {
        self.commit_history();
        HistoryStep {
            pushes: self.history_push_count,
            depth: self.history.past.len(),
        }
    }

    /// Put everything back as it was when `step` began and forget the step,
    /// as if the gesture had not happened. False, changing nothing, when
    /// another write came in between: that one must not be lost.
    pub fn drop_history_step(&mut self, step: HistoryStep) -> bool {
        if step.pushes != self.history_push_count || step.depth != self.history.past.len() {
            return false;
        }
        let Some(before) = self.history.past.pop_back() else {
            return false;
        };
        self.restore(before);
        self.reconcile_library_masters();
        true
    }

    /// Materialize and restore all undoable editor state from a snapshot.
    pub(crate) fn restore(&mut self, snapshot: EditorSnapshot) {
        self.doc = snapshot.doc.materialize();
        self.restore_beside_document(snapshot);
    }

    /// [`restore`](Self::restore) when `current` is the snapshot just taken
    /// of this state, anchored on `snapshot`: subtrees both share stay where
    /// they are instead of being cloned.
    fn restore_from_current(&mut self, snapshot: EditorSnapshot, current: &EditorSnapshot) {
        let mut live = current.doc.skeleton().clone();
        std::mem::swap(&mut live, &mut self.doc);
        self.doc = snapshot.doc.materialize_reusing(live, &current.doc);
        self.restore_beside_document(snapshot);
    }

    /// Everything a snapshot restores next to the document.
    fn restore_beside_document(&mut self, snapshot: EditorSnapshot) {
        self.selection = snapshot.selection;
        self.ui.active_page_index = snapshot.active_page_index;
        self.components = snapshot.components.materialize();
        self.app_state_owner = snapshot.app_state_owner;
        self.ui.variables.fill_refs = snapshot.fill_refs;
        self.ui.variables.stroke_refs = snapshot.stroke_refs;
        self.editor_ui.preserve_authored_geometry = snapshot.preserve_authored_geometry;
        self.editor_ui.kit_masters = snapshot.kit_masters;
        self.revision = snapshot.revision;
        self.sync_dirty_flag();
    }

    /// Undo the last change. Returns false when the undo stack is empty.
    pub fn undo(&mut self) -> bool {
        // A Pencil stroke still being drawn would otherwise commit on
        // release over the restored document and clear the redo stack.
        let _ = self.cancel_pencil_stroke();
        let Some(previous) = self.history.past.pop_back() else {
            return false;
        };
        let current = self.snapshot_for_history_with_anchor(Some(&previous));
        self.restore_from_current(previous, &current);
        self.history.future.push_back(current);
        self.reconcile_library_masters();
        true
    }

    /// Redo the last undone change. Returns false when redo is empty.
    pub fn redo(&mut self) -> bool {
        let _ = self.cancel_pencil_stroke();
        let Some(next) = self.history.future.pop_back() else {
            return false;
        };
        let current = self.snapshot_for_history_with_anchor(Some(&next));
        self.restore_from_current(next, &current);
        self.history.past.push_back(current);
        self.reconcile_library_masters();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_history_has_no_undo_or_redo() {
        let h = History::new();
        assert!(!h.can_undo());
        assert!(!h.can_redo());
    }
}
