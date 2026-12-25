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

use std::collections::VecDeque;

use jian_ops_schema::node::PenNode;
use jian_ops_schema::sizing::SizingBehavior;

use crate::history::{EditorSnapshot, HISTORY_CAP};
use crate::history_snapshot::SharedDoc;
use crate::node_id::NodeId;
use crate::pen_node_ext::PenNodeExt;
use crate::selection::SelectionState;
use crate::state::EditorState;
use crate::walkers;

/// The undo step a running gesture committed when it began, and what the
/// gesture did since. Its own writes cost no walk of the document; reading
/// the old places back does, once, after a refusal somebody wrote into.
#[derive(Debug)]
pub struct HistoryStep {
    /// Generation and revision after the last write that is accounted for.
    at: (u64, u64),
    /// Another writer changed the document since the gesture began.
    others_wrote: bool,
    /// What the step took from the undo and redo stacks.
    evicted: Option<EditorSnapshot>,
    redo: VecDeque<EditorSnapshot>,
    /// The document, page and selection the gesture found.
    before: SharedDoc,
    page: usize,
    selection: SelectionState,
    /// The nodes it moved, and how far.
    nodes: Vec<NodeId>,
    moved: (f64, f64),
    /// `moved` when another write was last noticed.
    moved_before_others: (f64, f64),
    /// Copies it made (an Option-drag).
    copies: Vec<NodeId>,
    /// Nodes it put somewhere else on the way, as it left them.
    placed: Vec<(NodeId, Spot)>,
}

/// Everything a drag writes to a node.
#[derive(Debug, Clone, PartialEq)]
struct Spot {
    parent: Option<NodeId>,
    x: Option<f64>,
    y: Option<f64>,
    size: Option<(Option<SizingBehavior>, Option<SizingBehavior>)>,
    /// `HistoryStep::moved` when this was read.
    moved: (f64, f64),
}

impl Spot {
    fn of(node: &PenNode, parent: Option<NodeId>, moved: (f64, f64)) -> Self {
        let base = node.base();
        Self {
            parent,
            x: base.x,
            y: base.y,
            size: node.size().map(|(w, h)| (w.clone(), h.clone())),
            moved,
        }
    }
}

impl HistoryStep {
    fn stamp(state: &EditorState) -> (u64, u64) {
        (state.document_generation, state.revision)
    }

    /// Look for writes that were not the gesture's. Called before each of its
    /// own.
    pub fn notice_writes(&mut self, state: &EditorState) {
        let now = Self::stamp(state);
        if self.at != now {
            self.at = now;
            self.others_wrote = true;
            self.moved_before_others = self.moved;
        }
    }

    /// The gesture itself just moved the selection by `(dx, dy)`, or wrote
    /// something else.
    pub fn wrote(&mut self, state: &EditorState, (dx, dy): (f64, f64)) {
        self.moved.0 += dx;
        self.moved.1 += dy;
        // Nearly always the same nodes as in the move before.
        if self.nodes != state.selection.set {
            for id in &state.selection.set {
                if !self.nodes.contains(id) {
                    self.nodes.push(id.clone());
                }
            }
        }
        self.at = Self::stamp(state);
    }

    /// The gesture itself just replaced the selection with copies of it.
    pub fn copied(&mut self, state: &EditorState) {
        self.copies.extend(state.selection.set.iter().cloned());
    }

    /// The gesture itself just put the selected node somewhere else in the
    /// tree. Costs finding it there.
    pub fn placed(&mut self, state: &EditorState) {
        let id = &state.selection.anchor;
        self.placed.retain(|(placed, _)| placed != id);
        let children = state.active_children();
        let found =
            walkers::find_parent_and_index(children, id).zip(walkers::find_node(children, id));
        if let Some(((parent, _), node)) = found {
            self.placed
                .push((id.clone(), Spot::of(node, parent, self.moved)));
        }
    }

    /// Whether anybody but the gesture changed the document.
    pub(crate) fn others_wrote(&self) -> bool {
        self.others_wrote
    }

    /// Where `id` was when the gesture began: its place, the sibling before
    /// it and its index.
    fn origin(&self, id: &NodeId) -> Option<(Spot, Option<NodeId>, usize)> {
        let node = self.before.snapshot_find_node(self.page, id)?;
        let roots = match self.before.skeleton().pages.as_ref() {
            Some(_) => self.before.page_children(self.page)?,
            None => self.before.root_children(),
        };
        if let Some(index) = roots.iter().position(|root| root.id_str() == id.as_str()) {
            let after = index
                .checked_sub(1)
                .map(|at| NodeId::new(roots[at].id_str()));
            return Some((Spot::of(node, None, (0.0, 0.0)), after, index));
        }
        roots.iter().find_map(|root| {
            let root = std::slice::from_ref(root.as_ref());
            let (parent, index) = walkers::find_parent_and_index(root, id)?;
            let siblings = walkers::find_node(root, parent.as_ref()?)?.children()?;
            let after = index
                .checked_sub(1)
                .map(|at| NodeId::new(siblings[at].id_str()));
            Some((Spot::of(node, parent, (0.0, 0.0)), after, index))
        })
    }

    /// What to put on `node`, now at `now`, to undo the gesture: the value of
    /// `origin` wherever the gesture left its own (`own`), and another
    /// writer's value otherwise, without what the drag added to it.
    fn undo_on(&self, node: &mut PenNode, now: &Spot, own: &Spot, origin: &Spot) {
        let axis = |now: Option<f64>, own: Option<f64>, origin, moved: f64, since: f64| {
            let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
            let (at, from) = (now.unwrap_or(0.0), own.unwrap_or(0.0));
            if near(at, from) || near(at, from + moved) {
                return origin;
            }
            now.map(|at| ((at - since) * 1e6).round() / 1e6)
        };
        let (moved, before) = (self.moved, self.moved_before_others);
        let base = node.base_mut();
        base.x = axis(
            now.x,
            own.x,
            origin.x,
            moved.0 - own.moved.0,
            moved.0 - before.0,
        );
        base.y = axis(
            now.y,
            own.y,
            origin.y,
            moved.1 - own.moved.1,
            moved.1 - before.1,
        );
        if let (Some((w, h)), Some(own), Some(origin)) = (node.size_mut(), &own.size, &origin.size)
        {
            if *w == own.0 {
                w.clone_from(&origin.0);
            }
            if *h == own.1 {
                h.clone_from(&origin.1);
            }
        }
    }
}

impl EditorState {
    /// [`Self::commit_history`] at the start of a gesture that may turn out
    /// to be refused when it ends ([`Self::finish_gesture`]).
    pub fn commit_history_step(&mut self) -> HistoryStep {
        let snapshot = self.snapshot_for_history();
        let before = snapshot.doc.clone();
        let full = self.history.past.len() >= HISTORY_CAP;
        let evicted = full.then(|| self.history.past.pop_front()).flatten();
        let redo = std::mem::take(&mut self.history.future);
        self.history_push_past(snapshot);
        HistoryStep {
            at: HistoryStep::stamp(self),
            others_wrote: false,
            evicted,
            redo,
            before,
            page: self.ui.active_page_index,
            selection: self.selection.clone(),
            nodes: Vec::new(),
            moved: (0.0, 0.0),
            moved_before_others: (0.0, 0.0),
            copies: Vec::new(),
            placed: Vec::new(),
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
    /// came from is gone or has no room for it any more. The undo step stays:
    /// it now is the one of the other write.
    pub(crate) fn take_gesture_back(&mut self, step: &HistoryStep) -> bool {
        if step.at.0 != self.document_generation {
            // Another document: it has nothing of the gesture.
            return true;
        }
        let shown_page = std::mem::replace(&mut self.ui.active_page_index, step.page);
        for id in &step.copies {
            walkers::remove_from_children(self.active_children_mut(), id);
        }
        let mut whole = true;
        for id in step.nodes.iter().filter(|id| !step.copies.contains(id)) {
            whole &= self.take_node_back(step, id);
        }
        self.ui.active_page_index = shown_page;
        if !step.copies.is_empty() && self.selection.set == step.copies {
            let gone: Vec<&NodeId> = step
                .selection
                .set
                .iter()
                .filter(|id| walkers::find_node(self.active_children(), id).is_none())
                .collect();
            self.selection = match gone.is_empty() {
                true => step.selection.clone(),
                false => SelectionState::empty(),
            };
        }
        self.mark_document_changed();
        whole
    }

    fn take_node_back(&mut self, step: &HistoryStep, id: &NodeId) -> bool {
        let children = self.active_children();
        let found =
            walkers::find_parent_and_index(children, id).zip(walkers::find_node(children, id));
        let Some(((parent, _), node)) = found else {
            // Another writer deleted it.
            return true;
        };
        let now = Spot::of(node, parent, step.moved);
        let Some((origin, after, index)) = step.origin(id) else {
            return false;
        };
        let placed = step.placed.iter().find(|(placed, _)| placed == id);
        let own = placed.map_or(&origin, |(_, spot)| spot);
        // One another writer moved since stays where that put it.
        if placed.is_some() && now.parent == own.parent {
            let parent = origin.parent.as_ref();
            let fits = parent.is_none_or(|parent| {
                let node = walkers::find_node(self.active_children(), id);
                let there = walkers::find_node(self.active_children(), parent);
                there.is_some_and(PenNodeExt::is_container)
                    && !node.is_some_and(|node| walkers::descendant_contains(node, parent))
                    && self.fits_moved(id, Some(parent)).is_ok()
            });
            if !fits {
                return false;
            }
            let Some(node) = walkers::extract_node(self.active_children_mut(), id) else {
                return false;
            };
            let siblings = match parent {
                Some(parent) => walkers::find_node(self.active_children(), parent)
                    .and_then(PenNodeExt::children)
                    .map_or(&[][..], Vec::as_slice),
                None => self.active_children(),
            };
            let after = after.and_then(|after| {
                let mut ids = siblings.iter().map(PenNodeExt::id_str);
                Some(ids.position(|id| id == after.as_str())? + 1)
            });
            let index = after.unwrap_or(index);
            walkers::insert_into_parent(self.active_children_mut(), parent, Some(index), node);
        }
        let Some(node) = walkers::find_node_mut(self.active_children_mut(), id) else {
            return false;
        };
        step.undo_on(node, &now, own, &origin);
        true
    }
}

#[cfg(test)]
#[path = "gesture_step_tests.rs"]
mod tests;
