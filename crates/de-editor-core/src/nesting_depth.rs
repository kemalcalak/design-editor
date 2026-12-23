//! Keeping every document inside the nesting limit (#464).
//!
//! The loader refuses a source that nests deeper than
//! [`MAX_NODE_DEPTH`], so a write must not make one: the file it saved
//! would not open again. [`EditorState::apply_with_allocator`] checks every
//! command here, and the canvas edits that bypass it (drops, grouping,
//! paste, generation inserts) ask [`EditorState::fits_under`] first.
//!
//! Nothing here recurses: a check that needs stack in proportion to the
//! depth would fail on exactly the trees it is for.

pub use de_util::nesting_depth::{
    check_node_depth, json_depth, NestingDepthError, DOCUMENT_STACK_BYTES, MAX_NODE_DEPTH,
};

use crate::command::EditorCommand;
use crate::history::EditorSnapshot;
use crate::id_allocator::{DocumentIdAllocator, IdAllocError, IdAllocator};
use crate::instance_edit::InstanceEdit;
use crate::node_id::NodeId;
use crate::path_ops::PathCommand;
use crate::pen_node_ext::PenNodeExt;
use crate::state::EditorState;
use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;
use serde_json::Value;

/// Levels of nodes in the forest `nodes` (0 when empty). The nodes an
/// instance owns in its `descendants` count below the instance.
pub fn forest_depth(nodes: &[PenNode]) -> usize {
    let mut deepest = 0;
    let mut pending = vec![(nodes, 1)];
    while let Some((nodes, level)) = pending.pop() {
        for node in nodes {
            deepest = deepest.max(level + override_levels(node));
            if let Some(children) = node.children().filter(|c| !c.is_empty()) {
                pending.push((children, level + 1));
            }
        }
    }
    deepest
}

/// Levels of nodes in the deepest page of `doc`.
pub fn document_depth(doc: &PenDocument) -> usize {
    doc.pages
        .iter()
        .flatten()
        .map(|page| forest_depth(&page.children))
        .fold(forest_depth(&doc.children), usize::max)
}

/// Whether `doc` stays inside the nesting limit.
pub fn check_document(doc: &PenDocument) -> Result<(), NestingDepthError> {
    check_node_depth(document_depth(doc))
}

/// Node levels inside an instance's `descendants`: a replacement node and
/// each `children` list below it are two JSON levels apart.
fn override_levels(node: &PenNode) -> usize {
    let PenNode::Ref(instance) = node else {
        return 0;
    };
    let mut deepest = 0;
    let mut pending: Vec<(&Value, usize)> = instance
        .descendants
        .iter()
        .flat_map(|map| map.values())
        .map(|value| (value, 1))
        .collect();
    while let Some((value, level)) = pending.pop() {
        match value {
            Value::Object(fields) => {
                deepest = deepest.max(level + 1);
                pending.extend(fields.values().map(|v| (v, level + 1)));
            }
            Value::Array(items) => {
                deepest = deepest.max(level + 1);
                pending.extend(items.iter().map(|v| (v, level + 1)));
            }
            _ => {}
        }
    }
    deepest / 2
}

/// Level of the node `id` in `nodes`; `None` when it is not there.
fn level_of(nodes: &[PenNode], id: &NodeId) -> Option<usize> {
    let mut pending = vec![(nodes, 1)];
    while let Some((nodes, level)) = pending.pop() {
        for node in nodes {
            if node.id_str() == id.as_str() {
                return Some(level);
            }
            if let Some(children) = node.children() {
                pending.push((children, level + 1));
            }
        }
    }
    None
}

/// Whether `nodes` may become children of `parent` in the forest `roots`
/// without passing the nesting limit; a parent that is not there counts as
/// the page root.
pub(crate) fn fits_in(roots: &[PenNode], parent: &NodeId, nodes: &[PenNode]) -> bool {
    let level = level_of(roots, parent).unwrap_or(0);
    check_node_depth(level + forest_depth(nodes)).is_ok()
}

/// How many levels a command can add below the deepest node there is.
enum Growth {
    /// None: it writes fields, removes nodes, or adds a leaf at a page root.
    Flat,
    /// At most this many: the height of the nodes it brings.
    Adds(usize),
    /// At most the document's own depth: it moves or copies its nodes.
    Doubles,
    /// Not known before it runs: it builds nodes from a template, a
    /// component master or markup.
    Unknown,
}

/// Exhaustive on purpose (like `command_batch::batchable`): a new
/// `EditorCommand` variant fails to compile here until someone says whether
/// it can nest nodes deeper.
fn growth(state: &EditorState, cmd: &EditorCommand) -> Growth {
    use EditorCommand as C;
    let json = |text: &str| json_depth(text).map_or(Growth::Unknown, |d| Growth::Adds(d / 2));
    match cmd {
        C::InsertNode { .. } => Growth::Adds(1),
        C::PatchNodeData { patch_json, .. } => json(patch_json),
        C::EditInstanceDescendant { edit, .. } => match edit {
            InstanceEdit::Patch { patch_json } => json(patch_json),
            // An edit deep in nested instances stores its path as levels
            // of `descendants` too.
            InstanceEdit::Replace { .. } | InstanceEdit::InsertChildren { .. } => Growth::Unknown,
            InstanceEdit::Reset => Growth::Flat,
        },
        C::ReplaceSubtree { node, .. } => {
            Growth::Adds(forest_depth(std::slice::from_ref(node.as_ref())))
        }
        C::UpsertComponent { root, .. } | C::UpsertScreen { root, .. } => {
            Growth::Adds(forest_depth(std::slice::from_ref(root.as_ref())))
        }
        C::InsertSubtree { nodes, .. }
        | C::InsertAuthoredSubtree { nodes, .. }
        | C::InsertAuthoredSubtreePreservingRoots { nodes, .. } => {
            Growth::Adds(forest_depth(nodes))
        }
        C::AddPage { children, .. } => Growth::Adds(children.as_deref().map_or(0, forest_depth)),
        C::PasteClipboard { .. } => Growth::Adds(forest_depth(&state.clipboard)),
        C::GroupSelected | C::Path(PathCommand::CreateBooleanGroup { .. }) => Growth::Adds(1),
        C::MoveNode { .. } => Growth::Doubles,
        C::CopyNode { overrides_json, .. } => match overrides_json {
            Some(_) => Growth::Unknown,
            None => Growth::Doubles,
        },
        C::Instance(_)
        | C::ComponentSet(_)
        | C::ConvertToInstances(_)
        | C::CreateComponent { .. }
        | C::InstantiateKitComponent { .. }
        | C::AdoptSceneTemplate { .. }
        | C::RefineDesign { .. }
        | C::Library(_)
        | C::ImportSvg { .. } => Growth::Unknown,
        // Each command of a batch is applied, and checked, on its own.
        C::Batch { .. }
        | C::BatchInsert { .. }
        | C::Path(_)
        | C::ComponentProperty(_)
        | C::SetVariableColor { .. }
        | C::Interaction(_)
        | C::SetActiveAxisValue { .. }
        | C::CycleActiveAxisValue { .. }
        | C::UpdateNode { .. }
        | C::DeleteNode { .. }
        | C::ReplaceNode { .. }
        | C::SetVariableScalar { .. }
        | C::CreateVariable { .. }
        | C::DeleteVariable { .. }
        | C::RenameVariable { .. }
        | C::SetVariables { .. }
        | C::UpsertVariables { .. }
        | C::SetThemes { .. }
        | C::MergeThemePreset { .. }
        | C::MergeAppState { .. }
        | C::SetDesignMd { .. }
        | C::DeleteComponent { .. }
        | C::RenameComponent { .. }
        | C::SetActivePage { .. }
        | C::RenamePage { .. }
        | C::DeletePage { .. }
        | C::DuplicatePage { .. }
        | C::ReorderPage { .. }
        | C::ClearSelection
        | C::SetSelection { .. }
        | C::SetSelectionSet { .. }
        | C::ToggleNodeSelection { .. }
        | C::SetViewport { .. }
        | C::SetNodeFlag { .. }
        | C::SetNodeFlip { .. }
        | C::SetEllipseArc { .. }
        | C::AddNodeEffect { .. }
        | C::RemoveNodeEffect { .. }
        | C::SetEffectParam { .. }
        | C::SetEffectColor { .. }
        | C::SetShaderUniform { .. }
        | C::SetShaderSource { .. }
        | C::SetActiveTool { .. }
        | C::DuplicateSelected { .. }
        | C::DeleteSelected
        | C::NudgeSelected { .. }
        | C::UngroupSelected
        | C::ReorderSelected { .. }
        | C::SetNodeRotation { .. }
        | C::SetNodeText { .. }
        | C::SetNodeCornerRadius { .. }
        | C::SetNodeCorners { .. }
        | C::SetNodeFontSize { .. }
        | C::SetNodeFontWeight { .. }
        | C::SetNodeStrokeHex { .. }
        | C::SetNodeStrokeWidth { .. }
        | C::SetNodeStrokeSideWidth { .. }
        | C::SetNodeStrokeStyle { .. }
        | C::AlignSelected { .. }
        | C::Scale(_)
        | C::SetNodeFillHex { .. }
        | C::SetNodeName { .. }
        | C::SetImageVideoSrc { .. }
        | C::SetImageVideoPlayback { .. }
        | C::AddImageVideo { .. }
        | C::RemoveImageVideo { .. }
        | C::SetNodeLayoutProp { .. }
        | C::ReplaceFontFamily { .. }
        | C::ReplaceAllMatchingProperties { .. }
        | C::PromoteLegacyWidgets
        | C::RepairDuplicateIds
        | C::CopySelected
        | C::CutSelected
        | C::Undo
        | C::Redo => Growth::Flat,
    }
}

/// The state a command that may nest too deep is rolled back to.
pub(crate) struct NestingGuard {
    before: EditorSnapshot,
    depth_before: usize,
    pushes_before: u64,
    redo: std::collections::VecDeque<EditorSnapshot>,
}

impl EditorState {
    /// Whether `nodes` may become children of `parent` on the active page
    /// (`None` = the page root) without passing the nesting limit.
    pub fn fits_under(&self, parent: Option<&NodeId>, nodes: &[PenNode]) -> bool {
        fits_in(
            self.active_children(),
            parent.unwrap_or(&NodeId::NONE),
            nodes,
        )
    }

    /// Arm the depth check for `cmd`; `None` for the usual command, which
    /// cannot reach the limit from the depth the document has. Only the
    /// rest pay for a snapshot.
    pub(crate) fn nesting_guard(&mut self, cmd: &EditorCommand) -> Option<NestingGuard> {
        let growth = growth(self, cmd);
        if matches!(growth, Growth::Flat) {
            return None;
        }
        let depth_before = document_depth(&self.doc);
        let bound = match growth {
            Growth::Flat => return None,
            Growth::Adds(levels) => depth_before + levels,
            Growth::Doubles => depth_before * 2,
            Growth::Unknown => usize::MAX,
        };
        check_node_depth(bound).is_err().then(|| NestingGuard {
            before: self.snapshot_for_history(),
            depth_before,
            pushes_before: self.history_push_count,
            // A history push clears the redo stack; keep what a refused
            // command must hand back.
            redo: self.history.future.clone(),
        })
    }

    /// Undo a command that nested the document past the limit; true when it
    /// had to. A document already past it may still be edited, only not
    /// made worse.
    pub(crate) fn refuse_deep_nesting(&mut self, guard: NestingGuard) -> bool {
        let depth = document_depth(&self.doc);
        if check_node_depth(depth).is_ok() || depth <= guard.depth_before {
            return false;
        }
        for _ in guard.pushes_before..self.history_push_count {
            self.history.past.pop_back();
        }
        self.history.future = guard.redo;
        self.restore(guard.before);
        true
    }

    /// Why `cmd`, which this document refused, did not apply: the error when
    /// it would have nested nodes too deep, `None` for any other reason.
    /// Replays the command on a copy, so ask only after a refusal.
    pub fn nesting_refusal(&self, cmd: &EditorCommand) -> Option<NestingDepthError> {
        let commands = match cmd {
            EditorCommand::Batch { commands } => commands.as_slice(),
            other => std::slice::from_ref(other),
        };
        let mut copy = self.clone();
        for cmd in commands {
            let mut allocator = DocumentIdAllocator::sequential_for_document(&copy.doc).ok()?;
            let depth_before = document_depth(&copy.doc);
            let applied: Result<bool, IdAllocError> =
                copy.apply_unguarded(cmd.clone(), &mut allocator as &mut dyn IdAllocator);
            if !matches!(applied, Ok(true)) {
                return None;
            }
            let depth = document_depth(&copy.doc);
            if depth > depth_before {
                if let Err(error) = check_node_depth(depth) {
                    return Some(error);
                }
            }
        }
        None
    }
}

#[cfg(test)]
#[path = "nesting_depth_tests.rs"]
mod tests;
