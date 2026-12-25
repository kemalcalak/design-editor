//! Keeping every document inside the nesting limit (#464).
//!
//! The loader refuses a source that nests deeper than
//! [`MAX_NODE_DEPTH`], so a write must not make one: the file it saved
//! would not open again. A write adds nodes below one node, so it is
//! checked there: the level of that node plus the height of what it brings.
//! The level comes from the lookup that finds the node anyway
//! ([`locate`]), in the live tree. Nothing about the document's depth is
//! cached (`EditorState::doc` is public and written from many places, so a
//! cache could go stale) and nothing walks the document only for this.
//!
//! The crate's own tests also measure the whole document around every
//! command, so a write that forgets to ask fails there.
//!
//! Nothing here recurses: a check that needs stack in proportion to the
//! depth would fail on exactly the trees it is for.
//!
//! Instances count twice (#511): as the one level they are authored on, and
//! as the content they show ([`shown`]). The first decides whether a file
//! opens again, the second whether the canvas draws it whole.
//!
//! A mutator that refuses records why ([`EditorState::refuse_nesting`]), so
//! the canvas and MCP can say it.

pub use de_util::nesting_depth::{
    check_node_depth, json_depth, NestingDepthError, DOCUMENT_STACK_BYTES, MAX_NODE_DEPTH,
};

use crate::command::EditorCommand;
use crate::command_apply::command_page_index;
use crate::document_copy::PARALLEL_ROOTS;
use crate::node_id::NodeId;
use crate::pen_node_ext::PenNodeExt;
use crate::state::EditorState;
use crate::workers::on_workers;
use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;
use serde_json::{Map, Value};

#[path = "nesting_depth/refusal.rs"]
mod refusal;
#[path = "nesting_depth/shown.rs"]
mod shown;
pub use refusal::{NestingRefusal, CUT_INSTANCES_TOAST_KEY};
pub(crate) use shown::component_fits;
pub use shown::cut_instances;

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
    let pages = doc.pages.iter().flatten().flat_map(|page| &page.children);
    let roots: Vec<&PenNode> = doc.children.iter().chain(pages).collect();
    let depth = |root| forest_depth(std::slice::from_ref(root));
    on_workers(roots.len() >= PARALLEL_ROOTS, roots, depth)
        .into_iter()
        .max()
        .unwrap_or(0)
}

/// Whether `doc` stays inside the nesting limit.
pub fn check_document(doc: &PenDocument) -> Result<(), NestingDepthError> {
    check_node_depth(document_depth(doc))
}

/// Node levels inside an instance's `descendants`. An entry that holds nodes
/// is one level and each `children` list below it one more, which is two
/// brackets per level as in the plain tree. An entry that only overrides
/// fields adds none, so styling an instance never nests it deeper.
fn override_levels(node: &PenNode) -> usize {
    let mut deepest = 0;
    for_each_owned(node, |_, level| deepest = deepest.max(level));
    deepest
}

/// Visit the nodes an instance owns in its `descendants`, each with its
/// levels below the instance.
fn for_each_owned<'a>(node: &'a PenNode, mut visit: impl FnMut(&'a Value, usize)) {
    let PenNode::Ref(instance) = node else {
        return;
    };
    let entries = instance.descendants.iter().flat_map(|map| map.values());
    let mut pending: Vec<(&Value, usize)> = entries.map(|entry| (entry, 1)).collect();
    while let Some((node, level)) = pending.pop() {
        let children = node.get("children").and_then(Value::as_array);
        let nested = node.get("descendants").and_then(Value::as_object);
        // A bare field override is no node; a replacement names its type.
        if children.is_some() || nested.is_some() || node.get("type").is_some() {
            visit(node, level);
        }
        pending.extend(children.into_iter().flatten().map(|n| (n, level + 1)));
        pending.extend(
            nested
                .into_iter()
                .flat_map(|m| m.values())
                .map(|n| (n, level + 1)),
        );
    }
}

/// The nodes from a page root down to the first node `id` in `nodes`, both
/// included. Same order as `walkers::find_node`, so with duplicate ids it
/// ends at the node a write uses.
pub(crate) fn path_to<'a>(nodes: &'a [PenNode], id: &NodeId) -> Option<Vec<&'a PenNode>> {
    let mut open = vec![nodes.iter()];
    let mut path: Vec<&PenNode> = Vec::new();
    while let Some(siblings) = open.last_mut() {
        let Some(node) = siblings.next() else {
            open.pop();
            path.pop();
            continue;
        };
        if node.id_str() == id.as_str() {
            path.push(node);
            return Some(path);
        }
        if let Some(children) = node.children() {
            path.push(node);
            open.push(children.iter());
        }
    }
    None
}

/// The first node `id` in `nodes` and its level. Same order as
/// `walkers::find_node`, so with duplicate ids it is the node a write uses.
pub(crate) fn locate<'a>(nodes: &'a [PenNode], id: &NodeId) -> Option<(&'a PenNode, usize)> {
    let mut open = vec![nodes.iter()];
    while let Some(siblings) = open.last_mut() {
        let Some(node) = siblings.next() else {
            open.pop();
            continue;
        };
        if node.id_str() == id.as_str() {
            return Some((node, open.len()));
        }
        if let Some(children) = node.children() {
            open.push(children.iter());
        }
    }
    None
}

/// Whether nodes `height` levels high may become children of `parent` in
/// the forest `roots`. A parent that is not there passes: the write that
/// named it refuses itself, or falls back to the page root.
fn check_under(roots: &[PenNode], parent: &NodeId, height: usize) -> Result<(), NestingDepthError> {
    check_node_depth(height)?;
    if !parent.is_real() {
        return Ok(());
    }
    let level = locate(roots, parent).map_or(0, |(_, level)| level);
    check_node_depth(level + height)
}

/// [`check_under`] for the nodes themselves.
pub(crate) fn fits_in(roots: &[PenNode], parent: &NodeId, nodes: &[PenNode]) -> bool {
    check_under(roots, parent, forest_depth(nodes)).is_ok()
}

/// Whether `node` may stand at `level` in place of the node that is there.
pub(crate) fn fits_at(level: usize, node: &PenNode) -> bool {
    check_node_depth(level - 1 + forest_depth(std::slice::from_ref(node))).is_ok()
}

impl EditorState {
    /// Whether `nodes` may become children of the last node of `around` (a
    /// path from a page root; empty = the page root), as authored and with
    /// their instances expanded.
    fn check_placed(&self, around: &[&PenNode], nodes: &[PenNode]) -> Result<(), NestingRefusal> {
        check_node_depth(around.len() + forest_depth(nodes))?;
        self.check_expanded(around, nodes)
    }

    /// The expanded half of [`Self::check_placed`].
    pub(crate) fn check_expanded(
        &self,
        around: &[&PenNode],
        nodes: &[PenNode],
    ) -> Result<(), NestingRefusal> {
        if shown::fits_expanded(&self.doc, &self.components, around, nodes) {
            Ok(())
        } else {
            Err(NestingRefusal::Instances)
        }
    }

    /// [`Self::check_placed`] in the forest `roots`; a parent that is not
    /// there counts as the page root.
    fn check_nodes_under(
        &self,
        roots: &[PenNode],
        parent: &NodeId,
        nodes: &[PenNode],
    ) -> Result<(), NestingRefusal> {
        let around = parent.is_real().then(|| path_to(roots, parent)).flatten();
        self.check_placed(&around.unwrap_or_default(), nodes)
    }

    /// Whether `nodes` may become children of `parent` on the active page
    /// (`None` = the page root) without passing the nesting limit. A mutator
    /// that refuses hands the reason to [`Self::refuse_nesting`].
    pub fn fits_under(
        &self,
        parent: Option<&NodeId>,
        nodes: &[PenNode],
    ) -> Result<(), NestingRefusal> {
        self.check_nodes_under(
            self.active_children(),
            parent.unwrap_or(&NodeId::NONE),
            nodes,
        )
    }

    /// Whether `nodes` may be pasted at the page root; a refusal is
    /// recorded for the canvas message.
    pub fn admits_pasted(&mut self, nodes: &[PenNode]) -> bool {
        let checked = self.fits_under(None, nodes);
        if let Err(refusal) = checked {
            self.refuse_nesting(refusal);
        }
        checked.is_ok()
    }

    /// Whether the node `source` of the active page may move below `parent`
    /// (`None` = the page root). One whose instances are cut where it
    /// already is may go anywhere the file allows: moving it hides nothing
    /// more.
    pub(crate) fn fits_moved(
        &self,
        source: &NodeId,
        parent: Option<&NodeId>,
    ) -> Result<(), NestingRefusal> {
        self.check_moved(
            self.active_children(),
            source,
            parent.unwrap_or(&NodeId::NONE),
        )
    }

    /// [`Self::fits_moved`] in the forest `roots`.
    fn check_moved(
        &self,
        roots: &[PenNode],
        source: &NodeId,
        parent: &NodeId,
    ) -> Result<(), NestingRefusal> {
        let Some(path) = path_to(roots, source) else {
            return Ok(());
        };
        let Some((node, around)) = path.split_last() else {
            return Ok(());
        };
        let node = std::slice::from_ref(*node);
        self.check_nodes_under(roots, parent, node)
            .or_else(|refusal| match refusal {
                NestingRefusal::Instances if self.check_expanded(around, node).is_err() => Ok(()),
                refusal => Err(refusal),
            })
    }

    /// Whether a new group may take the place of `members`, siblings below
    /// `around`, and hold them one level further down.
    pub(crate) fn fits_grouped(
        &self,
        around: &[&PenNode],
        members: Vec<PenNode>,
    ) -> Result<(), NestingRefusal> {
        let was_cut = self.check_expanded(around, &members).is_err();
        let group = crate::pen_node_ext::make_group(String::new(), "", members);
        self.check_placed(around, &[group])
            .or_else(|refusal| match refusal {
                NestingRefusal::Instances if was_cut => Ok(()),
                refusal => Err(refusal),
            })
    }

    /// Whether `parent` on the active page is a container that nodes
    /// `height` levels high may go into; the page root (`NONE`) is one.
    pub(crate) fn accepts_children(&self, parent: &NodeId, height: usize) -> bool {
        if !parent.is_real() {
            return check_node_depth(height).is_ok();
        }
        locate(self.active_children(), parent).is_some_and(|(node, level)| {
            node.is_container() && check_node_depth(level + height).is_ok()
        })
    }

    /// Whether `nodes` may go into `parent` on the active page, a container
    /// or the page root (`NONE`).
    pub(crate) fn accepts_nodes(&self, parent: &NodeId, nodes: &[PenNode]) -> bool {
        if !parent.is_real() {
            return self.check_placed(&[], nodes).is_ok();
        }
        path_to(self.active_children(), parent).is_some_and(|around| {
            around.last().is_some_and(|node| node.is_container())
                && self.check_placed(&around, nodes).is_ok()
        })
    }

    /// Whether `node` may take the place of the node `id`, on any page.
    pub(crate) fn fits_in_place_of(
        &self,
        id: &NodeId,
        node: &PenNode,
    ) -> Result<(), NestingRefusal> {
        let pages = self.doc.pages.iter().flatten().map(|page| &page.children);
        let path = pages
            .chain([&self.doc.children])
            .find_map(|roots| path_to(roots, id));
        self.check_replacing(path.as_deref().unwrap_or_default(), node)
    }

    /// [`Self::fits_in_place_of`] for a node that shows what the one there
    /// already shows: only the authored levels are counted.
    pub(crate) fn nests_in_place_of(
        &self,
        id: &NodeId,
        node: &PenNode,
    ) -> Result<(), NestingRefusal> {
        let pages = self.doc.pages.iter().flatten().map(|page| &page.children);
        let level = pages
            .chain([&self.doc.children])
            .find_map(|roots| locate(roots, id))
            .map_or(1, |(_, level)| level);
        let height = forest_depth(std::slice::from_ref(node));
        Ok(check_node_depth(level - 1 + height)?)
    }

    /// Whether `node` may replace the last node of `path`. Where the current
    /// one is already cut, its replacement may be too: such a document stays
    /// editable.
    fn check_replacing(&self, path: &[&PenNode], node: &PenNode) -> Result<(), NestingRefusal> {
        let node = std::slice::from_ref(node);
        let Some((current, around)) = path.split_last() else {
            return self.check_placed(&[], node);
        };
        check_node_depth(around.len() + forest_depth(node))?;
        // Instances of a component show its new content too, so that is
        // checked as content of the component.
        let is_master = matches!(current, PenNode::Frame(frame) if frame.reusable == Some(true));
        let check = |of: &PenNode| match is_master {
            true => self.check_expanded(path, of.children().map_or(&[][..], Vec::as_slice)),
            false => self.check_expanded(around, std::slice::from_ref(of)),
        };
        check(&node[0]).or_else(|refusal| match check(current) {
            Err(_) => Ok(()),
            Ok(()) => Err(refusal),
        })
    }

    /// The nodes of the page a command names (`None` = the active page).
    fn command_roots(&self, page_id: Option<&str>) -> &[PenNode] {
        let page = command_page_index(self, page_id);
        match (self.doc.pages.as_deref(), page) {
            (Some(pages), Some(page)) if !pages.is_empty() => {
                pages.get(page).map_or(&[], |page| &page.children)
            }
            (_, Some(_)) => &self.doc.children,
            (_, None) => &[],
        }
    }

    /// Whether `cmd` would nest too deep, as far as the command itself
    /// tells: what it brings and where it puts it. Names the reason of a
    /// refusal; the write itself checks where it places its nodes.
    ///
    /// Exhaustive on purpose (like `command_batch::batchable`): a new
    /// `EditorCommand` variant fails to compile here until someone says
    /// whether it nests nodes.
    fn check_nesting(&self, cmd: &EditorCommand) -> Result<(), NestingRefusal> {
        use EditorCommand as C;
        match cmd {
            C::InsertNode {
                target_parent,
                page_id,
                ..
            } => Ok(check_under(
                self.command_roots(page_id.as_deref()),
                target_parent,
                1,
            )?),
            C::InsertSubtree {
                nodes,
                parent_id,
                page_id,
            }
            | C::InsertAuthoredSubtree {
                nodes,
                parent_id,
                page_id,
            }
            | C::InsertAuthoredSubtreePreservingRoots {
                nodes,
                parent_id,
                page_id,
            } => self.check_nodes_under(self.command_roots(page_id.as_deref()), parent_id, nodes),
            C::PatchNodeData {
                node_id,
                patch_json,
                page_id,
            } => self.check_patch(node_id, patch_json, page_id.as_deref()),
            C::ReplaceSubtree {
                node_id,
                node,
                page_id,
                ..
            } => {
                let path = path_to(self.command_roots(page_id.as_deref()), node_id);
                self.check_replacing(path.as_deref().unwrap_or_default(), node)
            }
            C::MoveNode {
                node_id,
                target_parent,
                page_id,
                ..
            } => self.check_moved(
                self.command_roots(page_id.as_deref()),
                node_id,
                target_parent,
            ),
            C::CopyNode {
                node_id,
                target_parent,
                overrides_json,
                page_id,
            } => self.check_copy(
                node_id,
                target_parent,
                overrides_json.as_deref(),
                page_id.as_deref(),
            ),
            C::AddPage { children, .. } => {
                self.check_placed(&[], children.as_deref().unwrap_or_default())
            }
            // Only running them tells what they build
            // ([`finds_depth_running`]).
            C::EditInstanceDescendant { .. }
            | C::Instance(_)
            | C::InstantiateKitComponent { .. }
            | C::ComponentSet(_)
            | C::ConvertToInstances(_)
            | C::UpsertComponent { .. }
            | C::UpsertScreen { .. }
            | C::ImportSvg { .. }
            | C::PasteClipboard { .. }
            | C::GroupSelected
            | C::Path(_) => Ok(()),
            // [`Self::nesting_refusal`] asks for each command of a batch.
            C::Batch { .. } => Ok(()),
            // Nodes of a loaded document (a template, a library master) at
            // a page root, where they fit as they are.
            C::AdoptSceneTemplate { .. } | C::Library(_) => Ok(()),
            // These write fields, remove nodes, or add beside a node what
            // it already holds.
            C::BatchInsert { .. }
            | C::RefineDesign { .. }
            | C::CreateComponent { .. }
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
            | C::Redo => Ok(()),
        }
    }

    /// [`Self::check_nesting`] of a patch, which may bring `children`.
    fn check_patch(
        &self,
        node_id: &NodeId,
        patch_json: &str,
        page_id: Option<&str>,
    ) -> Result<(), NestingRefusal> {
        let Some(path) = path_to(self.command_roots(page_id), node_id) else {
            return Ok(());
        };
        // One that makes no node is refused for that.
        let current = path.last().expect("ends at the node");
        let Some(patched) = crate::command_node::patched_node(current, patch_json) else {
            return Ok(());
        };
        if serde_json::from_str(patch_json).is_ok_and(|patch| patch_brings_nodes(&patch)) {
            return self.check_replacing(&path, &patched);
        }
        let height = forest_depth(std::slice::from_ref(&patched));
        Ok(check_node_depth(path.len() - 1 + height)?)
    }

    /// [`Self::check_nesting`] of a copy of `node_id` below `parent`.
    fn check_copy(
        &self,
        node_id: &NodeId,
        parent: &NodeId,
        overrides: Option<&str>,
        page_id: Option<&str>,
    ) -> Result<(), NestingRefusal> {
        let roots = self.command_roots(page_id);
        let Some((node, _)) = locate(roots, node_id) else {
            return Ok(());
        };
        if overrides.is_none() {
            return self.check_nodes_under(roots, parent, std::slice::from_ref(node));
        }
        match crate::command_node::overridden_copy(node, overrides) {
            Some(copy) => self.check_nodes_under(roots, parent, &[copy]),
            None => Ok(()),
        }
    }

    /// Why `cmd`, which a document like this one refused, did not apply:
    /// the reason when it would have nested nodes too deep, `None` for any
    /// other. Costs a lookup of the nodes the command names; one that only
    /// finds out while it runs ([`finds_depth_running`]) is run again
    /// on a copy of the document, so ask only about a refused command.
    pub fn nesting_refusal(&self, cmd: &EditorCommand) -> Option<NestingRefusal> {
        let commands = match cmd {
            EditorCommand::Batch { commands } => commands.as_slice(),
            other => std::slice::from_ref(other),
        };
        let told = commands
            .iter()
            .find_map(|cmd| self.check_nesting(cmd).err());
        if told.is_some() || !commands.iter().any(finds_depth_running) {
            return told;
        }
        let mut trial = self.clone();
        trial.nesting_refused = None;
        if trial.apply(cmd.clone()) {
            return None;
        }
        trial.nesting_refused
    }
}

/// Whether a node patch may change which nodes the node shows. Most patches
/// style it, and measuring what the instances in a board show for each of
/// those would only cost.
pub(crate) fn patch_brings_nodes(patch: &Map<String, Value>) -> bool {
    ["children", "descendants", "ref", "type", "variant"]
        .into_iter()
        .any(|key| patch.contains_key(key))
}

/// Whether only running `cmd` tells what nodes it builds. These record the
/// refusal themselves ([`EditorState::refuse_nesting`]).
fn finds_depth_running(cmd: &EditorCommand) -> bool {
    use EditorCommand as C;
    matches!(
        cmd,
        C::EditInstanceDescendant { .. }
            | C::Instance(_)
            | C::InstantiateKitComponent { .. }
            | C::ComponentSet(_)
            | C::ConvertToInstances(_)
            | C::UpsertComponent { .. }
            | C::UpsertScreen { .. }
            | C::ImportSvg { .. }
            | C::PasteClipboard { .. }
            | C::GroupSelected
            | C::Path(_)
    )
}

#[cfg(test)]
#[path = "nesting_depth_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "nesting_depth/shown_tests.rs"]
mod shown_tests;
