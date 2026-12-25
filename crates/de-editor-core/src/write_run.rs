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
//! - the highest `n{N}` counter in use is searched once and kept up to date
//!   by the commands listed in [`keeps_known_ids`]; any other command drops it,
//!   and the next one that needs it searches again. Ids above it are free
//!   without looking, and a program's own nodes carry nothing else. Any other
//!   id is searched in the document, and from the second search on the ids in
//!   use are collected and kept the same way;
//! - where instances stand is found once for the nesting checks and kept by
//!   the commands listed in [`keeps_instance_uses`].

use std::collections::HashSet;

use jian_ops_schema::node::PenNode;

use crate::command::EditorCommand;
use crate::command_node::remap_subtree_ids_mapping;
use crate::id_allocator::{DocumentIdAllocator, IdAllocError, IdAllocator, SequentialIdAllocator};
use crate::node_id::NodeId;
use crate::pen_node_ext::PenNodeExt;
use crate::state::EditorState;
use crate::walkers;

/// The state of an open run (`EditorState::write_run`).
#[derive(Debug, Clone, Default)]
pub(crate) struct WriteRun {
    /// The highest `n{N}` counter among the ids (0 when there is none, as
    /// [`EditorState::max_node_id`]).
    max: Option<u64>,
    /// Every page and node id in the document.
    taken: Option<HashSet<NodeId>>,
    /// Whether the document was searched for ids since they last changed.
    searched: bool,
    /// Where the last insert found its parent.
    parent: Option<KnownPlace>,
}

/// The first node with this id on this page, by child indices. Programs
/// insert many children into one parent, and finding it again walks every
/// board before its own.
#[derive(Debug, Clone)]
struct KnownPlace {
    page_index: usize,
    id: NodeId,
    path: Vec<usize>,
}

impl EditorState {
    /// Open a run on this state; it stays open for the state's lifetime.
    /// For a simulation, whose undo history nobody reads.
    pub fn begin_write_run(&mut self) {
        self.write_run.get_or_insert_with(WriteRun::default);
        self.instance_uses.get_or_insert_with(Default::default);
    }

    /// Close the run.
    pub(crate) fn end_write_run(&mut self) {
        self.write_run = None;
        self.instance_uses = None;
    }

    /// Whether a run is open.
    pub fn in_write_run(&self) -> bool {
        self.write_run.is_some()
    }

    /// The highest `n{N}` counter in use, while a run is open.
    fn known_max(&mut self) -> Option<u64> {
        let known = self.write_run.as_ref()?.max;
        let max = known.unwrap_or_else(|| self.max_node_id());
        self.write_run.as_mut()?.max = Some(max);
        Some(max)
    }

    /// Whether no node or page of the document uses one of `ids`; `leaving`
    /// is about to be deleted and does not count.
    pub(crate) fn ids_are_free(&mut self, ids: &HashSet<&str>, leaving: Option<&NodeId>) -> bool {
        // The counter of every id in use is at most the known one.
        let max = self.known_max();
        let unsure: HashSet<&str> = ids
            .iter()
            .filter(|id| {
                max.is_none_or(|max| walkers::parse_n_id(id).is_none_or(|counter| counter <= max))
            })
            .filter(|id| leaving.is_none_or(|leaving| leaving.as_str() != **id))
            .copied()
            .collect();
        if unsure.is_empty() {
            return true;
        }
        let collect = self
            .write_run
            .as_ref()
            .is_some_and(|run| run.searched && run.taken.is_none());
        let collected = collect.then(|| self.collect_node_ids());
        if let Some(run) = self.write_run.as_mut() {
            run.searched = true;
            if collected.is_some() {
                run.taken = collected;
            }
            if let Some(taken) = &run.taken {
                return !unsure.iter().any(|id| taken.contains(&NodeId::new(*id)));
            }
        }
        !self.uses_any_id(&unsure)
    }

    /// Forget the ids in use: a command may have changed them.
    pub(crate) fn forget_known_ids(&mut self) {
        if let Some(run) = self.write_run.as_mut() {
            *run = WriteRun::default();
        }
    }

    /// [`Self::apply_measured`], keeping what the nesting checks know about
    /// the document through the commands that count their changes.
    fn apply_counted(
        &mut self,
        cmd: EditorCommand,
        allocator: &mut dyn IdAllocator,
    ) -> Result<bool, IdAllocError> {
        let counted = keeps_instance_uses(&cmd);
        if !counted {
            self.forget_instance_uses();
        }
        let outcome = self.apply_measured(cmd, allocator);
        if !counted || !matches!(outcome, Ok(true)) {
            self.forget_instance_uses();
        }
        outcome
    }

    /// The components around the children of `parent` on the active page:
    /// what an instance inserted there must not show.
    pub fn components_holding(&mut self, parent: &NodeId) -> Vec<String> {
        let Some(path) = self.parent_path(parent) else {
            return Vec::new();
        };
        let context = self.props_context();
        (1..=path.len())
            .filter_map(|depth| walkers::node_at(self.active_children(), &path[..depth]))
            .filter(|node| context.is_master(node))
            .map(|node| node.id_str().to_string())
            .collect()
    }

    /// The path of the first node named `id` on the active page, remembered
    /// while the run only appends new nodes: those carry fresh ids, so none
    /// can become an earlier match.
    pub(crate) fn parent_path(&mut self, id: &NodeId) -> Option<Vec<usize>> {
        let page_index = self.ui.active_page_index;
        let known = self.write_run.as_ref().and_then(|run| run.parent.as_ref());
        if let Some(known) = known {
            let here = known.page_index == page_index && known.id == *id;
            let node = walkers::node_at(self.active_children(), &known.path);
            if here && node.is_some_and(|node| node.id_str() == id.as_str()) {
                return Some(known.path.clone());
            }
        }
        let path = walkers::find_path(self.active_children(), id)?;
        if let Some(run) = self.write_run.as_mut() {
            run.parent = Some(KnownPlace {
                page_index,
                id: id.clone(),
                path: path.clone(),
            });
        }
        Some(path)
    }

    /// Record `nodes`, about to be inserted, in the open run.
    pub(crate) fn note_known_nodes(&mut self, nodes: &[PenNode]) {
        let Some(run) = self.write_run.as_mut() else {
            return;
        };
        if let Some(taken) = run.taken.as_mut() {
            walkers::collect_ids(nodes, taken);
        }
        if let Some(max) = run.max.as_mut() {
            *max = nodes.iter().map(walkers::max_id_walk).fold(*max, u64::max);
        }
    }

    /// Apply a command using the caller's document-wide id policy.
    ///
    /// Validation failures remain `Ok(false)`; allocator exhaustion is typed
    /// so the host can report it instead of minting a fallback id. A command
    /// that would nest nodes past the loader's limit is refused the same way
    /// ([`Self::nesting_refusal`] then tells why, #464).
    pub fn apply_with_allocator(
        &mut self,
        cmd: EditorCommand,
        allocator: &mut dyn IdAllocator,
    ) -> Result<bool, IdAllocError> {
        if !self.in_write_run() {
            // Inside a batch the first reason is kept for the whole of it.
            self.forget_nesting_refusal();
        }
        if !only_appends(&cmd) {
            if let Some(run) = self.write_run.as_mut() {
                run.parent = None;
            }
        }
        if !self.in_write_run() || keeps_known_ids(&cmd) {
            let outcome = self.apply_counted(cmd, allocator);
            if !matches!(outcome, Ok(true)) {
                self.forget_known_ids();
            }
            return outcome;
        }
        self.forget_known_ids();
        let outcome = self.apply_counted(cmd, allocator);
        self.forget_known_ids();
        outcome
    }

    /// The sequential allocator [`EditorState::apply`] hands a command.
    pub(crate) fn document_allocator(&mut self) -> Result<DocumentIdAllocator, IdAllocError> {
        let Some(max) = self.known_max() else {
            return SequentialIdAllocator::for_document(&self.doc, 1)
                .map(DocumentIdAllocator::AboveDocument);
        };
        let next = max.checked_add(1);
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
        // Every counter from here on is above all ids in use, so there is
        // nothing to collide with but the fresh ids themselves.
        let seed = match self.known_max() {
            Some(max) => max.checked_add(1)?,
            None => self.next_node_id_seed()?,
        };
        let mut next = seed.max(floor);
        let map = remap_subtree_ids_mapping(nodes, &mut next, &mut HashSet::new())?;
        Some((map, next))
    }
}

/// Whether `cmd` leaves every node of the document where it is.
fn only_appends(cmd: &EditorCommand) -> bool {
    use EditorCommand as C;
    matches!(
        cmd,
        C::InsertAuthoredSubtree { .. }
            | C::InsertAuthoredSubtreePreservingRoots { .. }
            | C::MergeAppState { .. }
    )
}

/// Whether applying `cmd` leaves the known ids right: it changes no id, or
/// (an authored insert, an insert into a slot) records the ones it adds. A
/// short list on purpose; anything else costs one more collection, never a
/// wrong id.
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
        // Adds nodes to an instance's content and takes none away.
        C::ComponentProperty(command) => matches!(
            command.as_ref(),
            crate::ComponentPropertyCommand::Slot(crate::component_props::SlotWrite {
                edit: crate::component_props::SlotEdit::Insert { .. },
                ..
            })
        ),
        C::PatchNodeData {
            node_id,
            patch_json,
            ..
        } => plain(node_id) && !patch_may_change_ids(patch_json),
        _ => false,
    }
}

/// Whether applying `cmd` leaves right where instances are known to stand:
/// it changes no instance and no component, or counts what it adds and moves
/// (`nesting_depth::uses`). A short list, as in [`keeps_known_ids`].
fn keeps_instance_uses(cmd: &EditorCommand) -> bool {
    use crate::instance_command::InstanceCommand;
    use EditorCommand as C;
    match cmd {
        C::Instance(command) => matches!(**command, InstanceCommand::Insert { .. }),
        C::PatchNodeData { patch_json, .. } => {
            let names = |key: &str| patch_json.contains(key);
            keeps_known_ids(cmd) && !names("\"ref\"") && !names("\"reusable\"")
        }
        _ => keeps_known_ids(cmd),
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
