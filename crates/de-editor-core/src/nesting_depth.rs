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
//! Whatever refuses a write records why ([`EditorState::refuse_nesting`]),
//! at the place that knows, so the canvas and MCP can say it without
//! running the write again.

pub use de_util::nesting_depth::{
    check_node_depth, json_depth, NestingDepthError, DOCUMENT_STACK_BYTES, MAX_NODE_DEPTH,
};

use crate::components::ComponentLibrary;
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
#[path = "nesting_depth/uses.rs"]
mod uses;
pub use refusal::{NestingRefusal, CUT_INSTANCES_TOAST_KEY, NOT_ALL_BACK_TOAST_KEY};
pub use shown::cut_instances;
pub(crate) use shown::{component_fits, cuts_more};
pub(crate) use uses::KeptUses;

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

/// Whether `nodes` as authored may become children of `parent` in the
/// forest `roots`. A parent that is not there passes: the write that named
/// it refuses itself, or falls back to the page root.
pub(crate) fn fits_in(roots: &[PenNode], parent: &NodeId, nodes: &[PenNode]) -> bool {
    let around = parent.is_real().then(|| locate(roots, parent)).flatten();
    let level = around.map_or(0, |(_, level)| level);
    check_node_depth(level + forest_depth(nodes)).is_ok()
}

/// Whether `node` may stand at `level` in place of the node that is there.
pub(crate) fn fits_at(level: usize, node: &PenNode) -> Result<(), NestingDepthError> {
    check_node_depth(level - 1 + forest_depth(std::slice::from_ref(node)))
}

/// What the checks read. A run of writes also shares where instances stand
/// ([`uses`]).
#[derive(Clone, Copy)]
pub(crate) struct NestingCheck<'a> {
    pub(crate) doc: &'a PenDocument,
    pub(crate) components: &'a ComponentLibrary,
    pub(crate) uses: Option<&'a KeptUses>,
}

impl<'a> NestingCheck<'a> {
    /// The path to the node `id`, on any page.
    pub(crate) fn path_of(&self, id: &NodeId) -> Option<Vec<&'a PenNode>> {
        let pages = self.doc.pages.iter().flatten().map(|page| &page.children);
        pages
            .chain([&self.doc.children])
            .find_map(|roots| path_to(roots, id))
    }

    /// Whether `nodes` may become children of the last node of `around` (a
    /// path from a page root; empty = the page root), as authored and with
    /// their instances expanded.
    fn placed(&self, around: &[&PenNode], nodes: &[PenNode]) -> Result<(), NestingRefusal> {
        check_node_depth(around.len() + forest_depth(nodes))?;
        self.expanded(around, nodes)
    }

    /// The expanded half of [`Self::placed`].
    pub(crate) fn expanded(
        &self,
        around: &[&PenNode],
        nodes: &[PenNode],
    ) -> Result<(), NestingRefusal> {
        if shown::fits_expanded(self.doc, self.components, self.uses, around, nodes) {
            Ok(())
        } else {
            Err(NestingRefusal::Instances)
        }
    }

    /// Whether `node` may replace the last node of `path`. Where the current
    /// one is already cut, its replacement may be too: such a document stays
    /// editable.
    pub(crate) fn replacing(
        &self,
        path: &[&PenNode],
        node: &PenNode,
    ) -> Result<(), NestingRefusal> {
        let node = std::slice::from_ref(node);
        let Some((current, around)) = path.split_last() else {
            return self.placed(&[], node);
        };
        check_node_depth(around.len() + forest_depth(node))?;
        // Instances of a component show its new content too, so that is
        // checked as content of the component.
        let is_master = matches!(current, PenNode::Frame(frame) if frame.reusable == Some(true));
        let check = |of: &PenNode| match is_master {
            true => self.expanded(path, of.children().map_or(&[][..], Vec::as_slice)),
            false => self.expanded(around, std::slice::from_ref(of)),
        };
        check(&node[0]).or_else(|refusal| match check(current) {
            Err(_) => Ok(()),
            Ok(()) => Err(refusal),
        })
    }

    /// Whether `nodes` may take the place of the children of the last node
    /// of `path`; content that is already cut may be replaced by more.
    pub(crate) fn as_children(
        &self,
        path: &[&PenNode],
        nodes: &[PenNode],
    ) -> Result<(), NestingRefusal> {
        self.placed(path, nodes).or_else(|refusal| {
            let current = path.last().and_then(|frame| frame.children());
            let was_cut = current.is_some_and(|nodes| self.expanded(path, nodes).is_err());
            match refusal {
                NestingRefusal::Instances if was_cut => Ok(()),
                refusal => Err(refusal),
            }
        })
    }
}

impl EditorState {
    fn nesting(&self) -> NestingCheck<'_> {
        NestingCheck {
            doc: &self.doc,
            components: &self.components,
            uses: self.instance_uses.as_ref(),
        }
    }

    /// [`NestingCheck::placed`].
    fn check_placed(&self, around: &[&PenNode], nodes: &[PenNode]) -> Result<(), NestingRefusal> {
        self.nesting().placed(around, nodes)
    }

    /// [`NestingCheck::expanded`].
    pub(crate) fn check_expanded(
        &self,
        around: &[&PenNode],
        nodes: &[PenNode],
    ) -> Result<(), NestingRefusal> {
        self.nesting().expanded(around, nodes)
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
        self.admits(checked)
    }

    /// Whether copies of `nodes` may be pasted below `parent` (`None` = the
    /// page root). As with a move, one the canvas did not draw whole where
    /// it was copied, or cannot anywhere, may go wherever the file allows.
    pub(crate) fn fits_pasted(
        &self,
        parent: Option<&NodeId>,
        nodes: &[PenNode],
    ) -> Result<(), NestingRefusal> {
        let around = parent.and_then(|id| path_to(self.active_children(), id));
        let around = around.unwrap_or_default();
        let checked = self.check_placed(&around, nodes);
        if checked != Err(NestingRefusal::Instances) {
            return checked;
        }
        let (copy, cut) = &self.clipboard_cut;
        let was_cut = |node: &PenNode| {
            (*copy == self.clipboard_generation
                && cut.iter().any(|id| id.as_str() == node.id_str()))
                || self
                    .check_expanded(&[], std::slice::from_ref(node))
                    .is_err()
        };
        nodes
            .iter()
            .filter(|node| !was_cut(node))
            .try_for_each(|node| self.check_placed(&around, std::slice::from_ref(node)))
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
    pub(crate) fn check_moved(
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
    /// `Err(None)` when it is no container.
    pub(crate) fn accepts_children(
        &self,
        parent: &NodeId,
        height: usize,
    ) -> Result<(), Option<NestingRefusal>> {
        let level = match parent.is_real() {
            false => 0,
            true => locate(self.active_children(), parent)
                .filter(|(node, _)| node.is_container())
                .map(|(_, level)| level)
                .ok_or(None)?,
        };
        check_node_depth(level + height).map_err(|refusal| Some(refusal.into()))
    }

    /// Whether `nodes` may go into `parent` on the active page, a container
    /// or the page root (`NONE`). `Err(None)` when it is no container.
    pub(crate) fn accepts_nodes(
        &self,
        parent: &NodeId,
        nodes: &[PenNode],
    ) -> Result<(), Option<NestingRefusal>> {
        let around = match parent.is_real() {
            false => Vec::new(),
            true => path_to(self.active_children(), parent)
                .filter(|path| path.last().is_some_and(|node| node.is_container()))
                .ok_or(None)?,
        };
        self.check_placed(&around, nodes).map_err(Some)
    }

    /// Whether `node` may take the place of the node `id`, on any page.
    pub(crate) fn fits_in_place_of(
        &self,
        id: &NodeId,
        node: &PenNode,
    ) -> Result<(), NestingRefusal> {
        let check = self.nesting();
        check.replacing(&check.path_of(id).unwrap_or_default(), node)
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
}

/// Whether a node patch may change which nodes the node shows. Most patches
/// style it, and measuring what the instances in a board show for each of
/// those would only cost.
pub(crate) fn patch_brings_nodes(patch: &Map<String, Value>) -> bool {
    ["children", "descendants", "ref", "type", "variant"]
        .into_iter()
        .any(|key| patch.contains_key(key))
}

#[cfg(test)]
#[path = "nesting_depth_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "nesting_depth/shown_tests.rs"]
mod shown_tests;
