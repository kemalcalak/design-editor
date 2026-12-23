//! Many document commands applied as one run.
//!
//! A `batch_design` program or an `execute` script applies thousands of
//! commands: one by one on its simulation, then again inside one
//! [`EditorCommand::Batch`]. Every one of them used to compare the whole
//! document against the undo history and to collect every id in it twice, so
//! a large write cost its size times the document's size. While a run is
//! open:
//!
//! - an authored insert records no undo step of its own. Inside a batch those
//!   steps were dropped again when the batch became one step, and a
//!   simulation has no undo;
//! - the ids in use are collected once and kept up to date by the commands
//!   listed in [`keeps_known_ids`]; any other command drops them, and the
//!   next one that needs them collects them again.

use std::collections::HashSet;

use jian_ops_schema::node::PenNode;

use crate::command::EditorCommand;
use crate::command_node::remap_subtree_ids_mapping;
use crate::id_allocator::{DocumentIdAllocator, IdAllocError, IdAllocator, SequentialIdAllocator};
use crate::node_id::NodeId;
use crate::state::EditorState;
use crate::walkers;

/// The state of an open run (`EditorState::write_run`).
#[derive(Debug, Clone, Default)]
pub(crate) struct WriteRun {
    ids: Option<KnownIds>,
}

/// Every page and node id in the document, and the highest `n{N}` counter
/// among them (0 when there is none, as [`EditorState::max_node_id`]).
#[derive(Debug, Clone)]
pub(crate) struct KnownIds {
    pub(crate) taken: HashSet<NodeId>,
    max: u64,
}

impl KnownIds {
    fn of(state: &EditorState) -> Self {
        Self {
            taken: state.collect_node_ids(),
            max: state.max_node_id(),
        }
    }

    /// Record the ids of nodes about to join the document.
    fn add(&mut self, nodes: &[PenNode]) {
        walkers::collect_ids(nodes, &mut self.taken);
        self.max = nodes
            .iter()
            .map(walkers::max_id_walk)
            .fold(self.max, u64::max);
    }
}

impl EditorState {
    /// Open a run on this state; it stays open for the state's lifetime.
    /// For a simulation, whose undo history nobody reads.
    pub fn begin_write_run(&mut self) {
        self.write_run.get_or_insert_with(WriteRun::default);
    }

    /// Whether a run is open.
    pub fn in_write_run(&self) -> bool {
        self.write_run.is_some()
    }

    /// The ids in use, while a run is open.
    pub(crate) fn known_ids(&mut self) -> Option<&mut KnownIds> {
        self.write_run.as_ref()?;
        if self.write_run.as_ref().is_some_and(|run| run.ids.is_none()) {
            let ids = KnownIds::of(self);
            self.write_run = Some(WriteRun { ids: Some(ids) });
        }
        self.write_run.as_mut()?.ids.as_mut()
    }

    /// Forget the ids in use: a command may have changed them.
    pub(crate) fn forget_known_ids(&mut self) {
        if let Some(run) = self.write_run.as_mut() {
            run.ids = None;
        }
    }

    /// Record `nodes`, about to be inserted, in the open run.
    pub(crate) fn note_known_nodes(&mut self, nodes: &[PenNode]) {
        if let Some(ids) = self.write_run.as_mut().and_then(|run| run.ids.as_mut()) {
            ids.add(nodes);
        }
    }

    /// Apply a command using the caller's document-wide id policy.
    ///
    /// Validation failures remain `Ok(false)`; allocator exhaustion is typed
    /// so the host can report it instead of minting a fallback id. A command
    /// that would nest nodes past the loader's limit is refused the same way
    /// ([`Self::nesting_refusal`] tells it apart, #464).
    pub fn apply_with_allocator(
        &mut self,
        cmd: EditorCommand,
        allocator: &mut dyn IdAllocator,
    ) -> Result<bool, IdAllocError> {
        if !self.in_write_run() || keeps_known_ids(&cmd) {
            let outcome = self.apply_measured(cmd, allocator);
            if !matches!(outcome, Ok(true)) {
                self.forget_known_ids();
            }
            return outcome;
        }
        self.forget_known_ids();
        let outcome = self.apply_measured(cmd, allocator);
        self.forget_known_ids();
        outcome
    }

    /// The sequential allocator [`EditorState::apply`] hands a command.
    pub(crate) fn document_allocator(&mut self) -> Result<DocumentIdAllocator, IdAllocError> {
        let Some(ids) = self.known_ids() else {
            return SequentialIdAllocator::for_document(&self.doc, 1)
                .map(DocumentIdAllocator::AboveDocument);
        };
        let next = ids.max.checked_add(1);
        Ok(DocumentIdAllocator::sequential(
            next.ok_or(IdAllocError::CounterExhausted)?,
        ))
    }

    /// The ids `allocator` must not hand out for this command. Collecting the
    /// document's is most of a small insert on a large file, and an allocator
    /// that starts above all of them cannot meet one. In a run earlier
    /// commands may have added higher ids since it was made.
    pub(crate) fn ids_to_avoid(&self, allocator: &dyn IdAllocator) -> HashSet<NodeId> {
        if allocator.is_above_document() && !self.in_write_run() {
            HashSet::new()
        } else {
            self.collect_node_ids()
        }
    }

    /// Give `nodes` fresh document ids, counting from `floor` or past the
    /// highest id in use, whichever is higher. Returns the authored → fresh
    /// map in tree order and the next counter; `None` once ids run out.
    pub fn assign_fresh_ids(
        &mut self,
        nodes: &mut [PenNode],
        floor: u64,
    ) -> Option<(Vec<(String, String)>, u64)> {
        if let Some(ids) = self.known_ids() {
            let mut next = ids.max.checked_add(1)?.max(floor);
            let map = remap_subtree_ids_mapping(nodes, &mut next, &mut ids.taken);
            match &map {
                // The nodes are not in the document yet: the insert that
                // brings them records them.
                Some(map) => {
                    for (_, fresh) in map {
                        ids.taken.remove(&NodeId::new(fresh.as_str()));
                    }
                }
                None => self.forget_known_ids(),
            }
            return map.map(|map| (map, next));
        }
        let mut next = self.next_node_id_seed()?.max(floor);
        let mut taken = self.collect_node_ids();
        let map = remap_subtree_ids_mapping(nodes, &mut next, &mut taken)?;
        Some((map, next))
    }
}

/// Whether applying `cmd` leaves the known ids right: it changes no id, or
/// (an authored insert) records the ones it adds. A short list on purpose;
/// anything else costs one more collection, never a wrong id.
pub(crate) fn keeps_known_ids(cmd: &EditorCommand) -> bool {
    use EditorCommand as C;
    // An `instance/child` path writes into the instance's own content.
    let plain = |id: &NodeId| !id.as_str().contains('/');
    match cmd {
        C::InsertAuthoredSubtree { .. }
        | C::InsertAuthoredSubtreePreservingRoots { .. }
        | C::MergeAppState { .. }
        | C::SetVariables { .. }
        | C::SetThemes { .. } => true,
        C::UpdateNode { node_id, .. }
        | C::MoveNode { node_id, .. }
        | C::SetNodeName { node_id, .. }
        | C::SetNodeText { node_id, .. }
        | C::SetNodeFillHex { node_id, .. } => plain(node_id),
        C::PatchNodeData {
            node_id,
            patch_json,
            ..
        } => plain(node_id) && !patch_may_change_ids(patch_json),
        _ => false,
    }
}

/// Whether a node patch names a field that holds ids, or a `type` whose
/// change can drop the children. An escaped key could hide one, so any
/// `\u` escape counts too.
fn patch_may_change_ids(patch_json: &str) -> bool {
    [
        "\"id\"",
        "\"type\"",
        "\"children\"",
        "\"descendants\"",
        "\\u",
    ]
    .iter()
    .any(|needle| patch_json.contains(needle))
}

#[cfg(test)]
#[path = "write_run_tests.rs"]
mod tests;
