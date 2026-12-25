//! The undo step of a canvas gesture that may be refused when it ends
//! (#511).
//!
//! A drag moves nodes on the way, so a refused drop has to take that back.
//! Nobody else waits for a drag to end: an agent's write, a fetched image or
//! a library sync can land in the middle of it, with or without an undo step
//! of its own. The gesture tells the step about its own writes
//! ([`HistoryStep::wrote`]); any other revision of the document is somebody
//! else's ([`HistoryStep::notice_writes`]), which is what makes a new kind of
//! writer safe without telling anyone. Alone, the gesture is undone by
//! putting its undo step back. Otherwise only what it did itself is undone,
//! node by node, and the other write stays.
//!
//! For that the step knows, per dragged node, what to go back to and what
//! the gesture last left there. Whenever another write is noticed the nodes
//! are read again: a value the gesture did not leave is the other writer's,
//! and becomes the one to go back to. Where that cannot be told, the node is
//! left alone and the message says so.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use jian_ops_schema::node::PenNode;
use jian_ops_schema::sizing::SizingBehavior;

use crate::history::{EditorSnapshot, HISTORY_CAP};
use crate::mutators::node_editable;
use crate::node_id::NodeId;
use crate::pen_node_ext::PenNodeExt;
use crate::selection::SelectionState;
use crate::state::EditorState;
use crate::walkers;

/// The undo step a running gesture committed when it began, and what the
/// gesture did since. Costs one walk of the page when the first node moves
/// and one per write somebody else makes meanwhile; none per move.
#[derive(Debug)]
pub struct HistoryStep {
    /// Generation and revision after the last write that is accounted for.
    at: (u64, u64),
    /// Another writer changed the document since the gesture began.
    others_wrote: bool,
    /// What the step took from the undo and redo stacks.
    evicted: Option<EditorSnapshot>,
    redo: VecDeque<EditorSnapshot>,
    /// The page (its id, when the document has pages) and selection the
    /// gesture found.
    page: Option<String>,
    selection: SelectionState,
    /// The shown page and the selection the nodes were last read for.
    dragged: (usize, Vec<NodeId>),
    nodes: Vec<DraggedNode>,
    /// Copies it made (an Option-drag).
    copies: Vec<NodeId>,
}

/// A node the gesture may have written to.
#[derive(Debug)]
struct DraggedNode {
    id: NodeId,
    /// What to go back to.
    origin: Spot,
    /// What the gesture left there, but for `travel`.
    left: Spot,
    /// How far it was moved since `left` was read.
    travel: (f64, f64),
    /// Whether moving the selection moves this node.
    moves: bool,
    /// The gesture put it somewhere else in the tree.
    placed: bool,
    /// Both the gesture and another writer put it somewhere: no telling where
    /// it belongs.
    unsure: bool,
}

/// Everything a drag writes to a node.
#[derive(Debug, Clone)]
struct Spot {
    parent: Option<NodeId>,
    /// The parent's children, this one included.
    siblings: Arc<Vec<NodeId>>,
    x: Option<f64>,
    y: Option<f64>,
    size: Option<(Option<SizingBehavior>, Option<SizingBehavior>)>,
}

/// Reads the nodes `ids` of a page in one walk.
struct Reader<'a> {
    ids: HashSet<&'a str>,
    selected: HashSet<&'a str>,
    found: HashMap<String, (Spot, bool)>,
}

impl Reader<'_> {
    fn read(&mut self, nodes: &[PenNode], parent: Option<&PenNode>, inside_dragged: bool) {
        let flows = parent.is_some_and(PenNodeExt::is_auto_layout_container);
        let mut siblings = None;
        for node in nodes {
            if self.found.len() == self.ids.len() {
                return;
            }
            let id = node.id_str();
            // What a move of the selection moves; see
            // `walkers::translate_editable_subtree`.
            let editable = self.selected.contains(id) && node_editable(node);
            if self.ids.contains(id) && !self.found.contains_key(id) {
                let siblings = siblings.get_or_insert_with(|| {
                    Arc::new(nodes.iter().map(|n| NodeId::new(n.id_str())).collect())
                });
                let base = node.base();
                let spot = Spot {
                    parent: parent.map(|parent| NodeId::new(parent.id_str())),
                    siblings: Arc::clone(siblings),
                    x: base.x,
                    y: base.y,
                    size: node.size().map(|(w, h)| (w.clone(), h.clone())),
                };
                let moves = editable && !flows && !inside_dragged;
                self.found.insert(id.to_owned(), (spot, moves));
            }
            if let Some(children) = node.children() {
                self.read(children, Some(node), inside_dragged || editable);
            }
        }
    }
}

/// `now` when it is not what the gesture left: `left` moved by `travel`.
fn others_value(now: Option<f64>, left: Option<f64>, travel: Option<f64>) -> bool {
    match travel {
        Some(by) => now.is_none_or(|now| (now - left.unwrap_or(0.0) - by).abs() > 1e-6),
        None => now != left,
    }
}

impl DraggedNode {
    /// Take over what other writers changed: `now` is what the node holds.
    fn compare(&mut self, now: &Spot) {
        let travelled = self.moves && self.travel != (0.0, 0.0);
        let x = others_value(now.x, self.left.x, travelled.then_some(self.travel.0));
        let y = others_value(now.y, self.left.y, travelled.then_some(self.travel.1));
        if self.placed {
            // Its coordinates and its parent are the gesture's; a value
            // another writer put there does not say where it was meant.
            self.unsure |= x || y || !self.stands_as_left(now);
        } else {
            // Moved with it, its coordinates may count from where the drag
            // had it.
            let dragged = travelled || (self.left.x, self.left.y) != (self.origin.x, self.origin.y);
            self.unsure |= dragged && (x || y) && self.left.parent != now.parent;
            self.origin.parent.clone_from(&now.parent);
            self.origin.siblings = Arc::clone(&now.siblings);
        }
        if x {
            self.origin.x = now.x;
        }
        if y {
            self.origin.y = now.y;
        }
        if let (Some(now), Some(left), Some(origin)) =
            (&now.size, &self.left.size, &mut self.origin.size)
        {
            if now.0 != left.0 {
                origin.0.clone_from(&now.0);
            }
            if now.1 != left.1 {
                origin.1.clone_from(&now.1);
            }
        }
    }

    /// Whether nobody moved the node among the siblings it had.
    fn stands_as_left(&self, now: &Spot) -> bool {
        let known: HashSet<&NodeId> = self.left.siblings.iter().collect();
        let there: HashSet<&NodeId> = now.siblings.iter().collect();
        let still = self.left.siblings.iter().filter(|id| there.contains(id));
        self.left.parent == now.parent
            && still.eq(now.siblings.iter().filter(|id| known.contains(id)))
    }
}

impl HistoryStep {
    fn stamp(state: &EditorState) -> (u64, u64) {
        (state.document_generation, state.revision)
    }

    /// Look for writes that were not the gesture's, and for nodes it is about
    /// to move for the first time. Called before each of its own writes.
    pub fn notice_writes(&mut self, state: &EditorState) {
        let now = Self::stamp(state);
        let changed = self.at != now;
        self.others_wrote |= changed;
        if self.at.0 != now.0 {
            // Another document: it has nothing of the gesture.
            self.nodes.clear();
            self.copies.clear();
        }
        self.at = now;
        if let (None, Some([first, ..])) = (&self.page, state.doc.pages.as_deref()) {
            // The one page there was has an id now.
            self.page = Some(first.id.clone());
        }
        let (shown, dragged) = &self.dragged;
        let same = *shown == state.ui.active_page_index && *dragged == state.selection.set;
        if changed || !same {
            self.read_nodes(state);
        }
    }

    fn read_nodes(&mut self, state: &EditorState) {
        self.dragged = (state.ui.active_page_index, state.selection.set.clone());
        let page = self.page_index(state);
        let shown = page == Some(state.ui.active_page_index);
        let selected = |id: &&NodeId| shown && !self.copies.contains(id);
        let selection: Vec<&NodeId> = self.dragged.1.iter().filter(selected).collect();
        let tracked = self.nodes.iter().map(|node| &node.id);
        let mut reader = Reader {
            ids: tracked
                .chain(selection.iter().copied())
                .map(NodeId::as_str)
                .collect(),
            selected: selection.iter().map(|id| id.as_str()).collect(),
            found: HashMap::new(),
        };
        if let Some(page) = page {
            reader.read(page_children(state, page), None, false);
        }
        let mut found = reader.found;
        let mut new = Vec::new();
        for id in selection {
            let known = self.nodes.iter().any(|node| node.id == *id);
            if let Some((spot, moves)) = (!known).then(|| found.remove(id.as_str())).flatten() {
                new.push(DraggedNode {
                    id: id.clone(),
                    origin: spot.clone(),
                    left: spot,
                    travel: (0.0, 0.0),
                    moves,
                    placed: false,
                    unsure: false,
                });
            }
        }
        for node in &mut self.nodes {
            let Some((now, moves)) = found.remove(node.id.as_str()) else {
                node.moves = false;
                continue;
            };
            node.compare(&now);
            node.left = now;
            node.travel = (0.0, 0.0);
            node.moves = moves;
        }
        self.nodes.extend(new);
    }

    /// Where the gesture's page is now; `None` once it is gone.
    fn page_index(&self, state: &EditorState) -> Option<usize> {
        let pages = state.doc.pages.as_deref().unwrap_or_default();
        match &self.page {
            Some(id) => pages.iter().position(|page| page.id == *id),
            None => Some(0),
        }
    }

    /// The gesture itself just moved the selection by `(dx, dy)`, or wrote
    /// something else.
    pub fn wrote(&mut self, state: &EditorState, (dx, dy): (f64, f64)) {
        for node in self.nodes.iter_mut().filter(|node| node.moves) {
            node.travel.0 += dx;
            node.travel.1 += dy;
        }
        self.at = Self::stamp(state);
    }

    /// The gesture itself just replaced the selection with copies of it. The
    /// sources stay where they are.
    pub fn copied(&mut self, state: &EditorState) {
        self.copies.clone_from(&state.selection.set);
        self.dragged = (state.ui.active_page_index, state.selection.set.clone());
        self.nodes.clear();
    }

    /// The gesture itself just put the selected node somewhere else in the
    /// tree. Costs finding it there.
    pub fn placed(&mut self, state: &EditorState) {
        let id = &state.selection.anchor;
        let Some(node) = self.nodes.iter_mut().find(|node| node.id == *id) else {
            return;
        };
        let mut reader = Reader {
            ids: HashSet::from([id.as_str()]),
            selected: state.selection.set.iter().map(NodeId::as_str).collect(),
            found: HashMap::new(),
        };
        reader.read(state.active_children(), None, false);
        if let Some((spot, moves)) = reader.found.remove(id.as_str()) {
            node.left = spot;
            node.moves = moves;
            node.travel = (0.0, 0.0);
            node.placed = true;
        }
    }

    /// Whether anybody but the gesture changed the document.
    pub(crate) fn others_wrote(&self) -> bool {
        self.others_wrote
    }
}

fn page_children(state: &EditorState, index: usize) -> &[PenNode] {
    match state.doc.pages.as_deref() {
        Some(pages) if !pages.is_empty() => pages
            .get(index)
            .map_or(&[], |page| page.children.as_slice()),
        _ => &state.doc.children,
    }
}

/// The index in `siblings` for a node that stood in `before`: behind the
/// nearest one that was ahead of it, else ahead of the nearest one behind.
fn index_among(siblings: &[PenNode], before: &[NodeId], id: &NodeId) -> usize {
    let at = before.iter().position(|sibling| sibling == id);
    let (ahead, behind) = before.split_at(at.unwrap_or(before.len()));
    let place = |id: &NodeId| {
        siblings
            .iter()
            .position(|node| node.id_str() == id.as_str())
    };
    (ahead.iter().rev().find_map(place).map(|index| index + 1))
        .or_else(|| behind.iter().find_map(place))
        .unwrap_or(siblings.len())
}

impl EditorState {
    /// [`Self::commit_history`] at the start of a gesture that may turn out
    /// to be refused when it ends ([`Self::finish_gesture`]).
    pub fn commit_history_step(&mut self) -> HistoryStep {
        let snapshot = self.snapshot_for_history();
        let full = self.history.past.len() >= HISTORY_CAP;
        let evicted = full.then(|| self.history.past.pop_front()).flatten();
        let redo = std::mem::take(&mut self.history.future);
        self.history_push_past(snapshot);
        let pages = self.doc.pages.as_deref().unwrap_or_default();
        let shown = self.ui.active_page_index.min(pages.len().saturating_sub(1));
        HistoryStep {
            at: HistoryStep::stamp(self),
            others_wrote: false,
            evicted,
            redo,
            page: pages.get(shown).map(|page| page.id.clone()),
            selection: self.selection.clone(),
            dragged: (0, Vec::new()),
            nodes: Vec::new(),
            copies: Vec::new(),
        }
    }

    /// Put everything back as it was when `step` began, undo and redo
    /// included, as if the gesture had not happened. Only while nobody else
    /// wrote: their change would go with it.
    pub(crate) fn drop_history_step(&mut self, step: HistoryStep) {
        debug_assert!(!step.others_wrote);
        let Some(before) = self.history.past.pop_back() else {
            return;
        };
        self.restore(before);
        self.history.future = step.redo;
        if let Some(oldest) = step.evicted {
            self.history.past.push_front(oldest);
        }
        self.reconcile_library_masters();
    }

    /// Undo what the gesture of `step` did to its nodes and leave every other
    /// write alone. False when a node could not go back, because the place it
    /// came from is gone, has no room for it any more, or cannot be told. The
    /// undo step stays: it now is the one of the other write. Call it on the
    /// document as [`HistoryStep::notice_writes`] last saw it.
    pub(crate) fn take_gesture_back(&mut self, step: &HistoryStep) -> bool {
        let Some(page) = step.page_index(self) else {
            // Deleted with everything on it.
            return true;
        };
        let shown_page = std::mem::replace(&mut self.ui.active_page_index, page);
        for id in &step.copies {
            walkers::remove_from_children(self.active_children_mut(), id);
        }
        let mut whole = true;
        for node in &step.nodes {
            whole &= self.take_node_back(node);
        }
        if !step.copies.is_empty() && self.selection.set == step.copies {
            let children = self.active_children();
            let there = |id: &NodeId| walkers::find_node(children, id).is_some();
            self.selection = match step.selection.set.iter().all(there) {
                true => step.selection.clone(),
                false => SelectionState::empty(),
            };
        }
        self.ui.active_page_index = shown_page;
        self.mark_document_changed();
        whole
    }

    fn take_node_back(&mut self, dragged: &DraggedNode) -> bool {
        let (id, origin) = (&dragged.id, &dragged.origin);
        let Some(node) = walkers::find_node(self.active_children(), id) else {
            // Another writer deleted it.
            return true;
        };
        if dragged.unsure {
            return false;
        }
        if dragged.placed {
            let parent = origin.parent.as_ref();
            let fits = parent.is_none_or(|parent| {
                walkers::find_node(self.active_children(), parent)
                    .is_some_and(PenNodeExt::is_container)
                    && !walkers::descendant_contains(node, parent)
                    && self.fits_moved(id, Some(parent)).is_ok()
            });
            if !fits {
                return false;
            }
            let Some(node) = walkers::extract_node(self.active_children_mut(), id) else {
                return false;
            };
            let children = self.active_children();
            let siblings = match parent {
                Some(parent) => walkers::find_node(children, parent)
                    .and_then(PenNodeExt::children)
                    .map_or(&[][..], Vec::as_slice),
                None => children,
            };
            let index = index_among(siblings, &origin.siblings, id);
            walkers::insert_into_parent(self.active_children_mut(), parent, Some(index), node);
        }
        let Some(node) = walkers::find_node_mut(self.active_children_mut(), id) else {
            return false;
        };
        node.base_mut().x = origin.x;
        node.base_mut().y = origin.y;
        if let (Some((width, height)), Some(size)) = (node.size_mut(), &origin.size) {
            width.clone_from(&size.0);
            height.clone_from(&size.1);
        }
        true
    }
}

#[cfg(test)]
#[path = "gesture_step_tests.rs"]
mod tests;
