//! Lookup index for canvas node drags.
//!
//! Every pointer move asks which container (or component slot, #376) lies
//! under the dragged node. [`CanvasDropCache`] holds the answer's static
//! part for a whole gesture: one walk of the page builds the containers
//! with their scene bounds, and one lookup describes the dragged node. A
//! drag only translates the selected nodes, so the host lets the cache
//! follow its own translations ([`CanvasDropCache::follow`]) and clears it
//! when the scene is rebuilt.
//!
//! Instances cost one entry each while indexing. The slot frames of an
//! instance are looked up when the dragged instance first comes over it.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use super::drag_flow::DragCommitPlan;
use crate::layout_scene::{LayoutScene, SceneNode};
use crate::{Point2D, Rect};
use de_editor_core::component_props::SlotDrop;
use de_editor_core::drag_mutators::{auto_layout_direction, DragDropTarget, FlexDirection};
use de_editor_core::editor_ui_state::{CanvasDropIndicator, CanvasOverlayLine, CanvasOverlayRect};
use de_editor_core::{EditorState, NodeId, PenNodeExt};
use jian_ops_schema::node::PenNode;

/// The drop index of the running gesture.
#[derive(Debug, Default)]
pub struct CanvasDropCache {
    page: Option<PageIndex>,
    dragged: Option<DraggedNode>,
    builds: usize,
}

impl CanvasDropCache {
    /// Forget everything: the tree or the scene changed.
    pub fn clear(&mut self) {
        self.page = None;
        self.dragged = None;
    }

    /// Page indexes built so far (tests).
    pub fn builds(&self) -> usize {
        self.builds
    }

    /// Whether the cache describes `state` as it is.
    pub fn is_current(&self, state: &EditorState) -> bool {
        self.page.as_ref().is_some_and(|page| page.key.is_of(state))
    }

    /// The document changed only by moving the selected nodes: what was
    /// [current](Self::is_current) before stays so.
    pub fn follow(&mut self, state: &EditorState) {
        if let Some(page) = self.page.as_mut() {
            page.key.document_revision = state.document_revision();
        }
    }

    /// The index for dragging `id`, built as far as it is missing.
    pub(super) fn index(
        &mut self,
        state: &EditorState,
        scene: &LayoutScene,
        id: &NodeId,
        excluded_ids: &[NodeId],
    ) -> Option<CanvasDropIndex<'_>> {
        let same_page = self
            .page
            .as_ref()
            .is_some_and(|page| page.key.matches(state, scene, excluded_ids));
        if !same_page {
            self.clear();
            self.builds += 1;
            self.page = Some(PageIndex::build(state, scene, excluded_ids)?);
        }
        if self.dragged.as_ref().is_none_or(|node| node.id != *id) {
            self.dragged = Some(DraggedNode::find(state, scene, id)?);
        }
        Some(CanvasDropIndex {
            page: self.page.as_ref()?,
            dragged: self.dragged.as_ref()?,
        })
    }
}

/// What a [`PageIndex`] was built from.
#[derive(Debug)]
struct IndexKey {
    document_generation: u64,
    document_revision: u64,
    active_page_index: usize,
    selected: Vec<NodeId>,
    excluded: Vec<NodeId>,
}

impl IndexKey {
    fn is_of(&self, state: &EditorState) -> bool {
        self.document_generation == state.document_generation()
            && self.document_revision == state.document_revision()
            && self.selected == state.selection.set
    }

    fn matches(&self, state: &EditorState, scene: &LayoutScene, excluded: &[NodeId]) -> bool {
        self.is_of(state)
            && self.active_page_index == scene.active_page_index
            && self.excluded == excluded
    }
}

/// The containers and slotted instances of the active page.
#[derive(Debug)]
struct PageIndex {
    key: IndexKey,
    entries: Vec<Entry>,
    movers: Vec<Mover>,
}

/// A selected node: it and all in it move with the drag, away from the
/// bounds in the index.
#[derive(Debug)]
struct Mover {
    scene_path: Vec<usize>,
    origin: Point2D,
}

#[derive(Debug)]
struct Entry {
    id: NodeId,
    /// A container's own box, an instance's visible one.
    bounds: Rect,
    /// The [`Mover`] that carries the entry.
    mover: Option<usize>,
    kind: EntryKind,
}

#[derive(Debug)]
enum EntryKind {
    Container {
        flex: Option<FlexDirection>,
        flex_children: Vec<(NodeId, Rect)>,
        entries: Vec<Entry>,
    },
    /// An instance of a component with slots.
    Instance {
        component: String,
        slots: OnceCell<Vec<IndexedSlot>>,
    },
}

#[derive(Debug)]
struct IndexedSlot {
    name: String,
    bounds: Rect,
    flex: Option<FlexDirection>,
    content: Vec<Rect>,
    /// Components of the nested instances the slot lies in.
    components: Vec<String>,
}

struct PageWalk<'a> {
    state: &'a EditorState,
    scene: HashMap<&'a str, &'a SceneNode>,
    selected: HashMap<&'a str, Vec<usize>>,
    excluded: HashSet<&'a str>,
    /// Whether a component has slots, asked once each.
    slotted: HashMap<&'a str, bool>,
    movers: Vec<Mover>,
}

impl PageIndex {
    fn build(state: &EditorState, scene: &LayoutScene, excluded_ids: &[NodeId]) -> Option<Self> {
        let page = scene.active_page()?;
        let mut walk = PageWalk {
            state,
            scene: HashMap::new(),
            selected: state
                .selection
                .set
                .iter()
                .map(|id| (id.as_str(), Vec::new()))
                .collect(),
            excluded: excluded_ids.iter().map(NodeId::as_str).collect(),
            slotted: HashMap::new(),
            movers: Vec::new(),
        };
        walk.collect_scene(&page.children, &mut Vec::new());
        let entries = walk.entries(state.active_children(), None);
        Some(Self {
            key: IndexKey {
                document_generation: state.document_generation(),
                document_revision: state.document_revision(),
                active_page_index: scene.active_page_index,
                selected: state.selection.set.clone(),
                excluded: excluded_ids.to_vec(),
            },
            entries,
            movers: walk.movers,
        })
    }
}

impl<'a> PageWalk<'a> {
    fn collect_scene(&mut self, nodes: &'a [SceneNode], path: &mut Vec<usize>) {
        for (index, node) in nodes.iter().enumerate() {
            path.push(index);
            if let Some(selected) = self.selected.get_mut(node.id.as_str()) {
                *selected = path.clone();
            }
            self.scene.insert(node.id.as_str(), node);
            self.collect_scene(&node.children, path);
            path.pop();
        }
    }

    fn entries(&mut self, nodes: &'a [PenNode], mover: Option<usize>) -> Vec<Entry> {
        nodes
            .iter()
            .filter_map(|node| self.entry(node, mover))
            .collect()
    }

    fn entry(&mut self, node: &'a PenNode, mover: Option<usize>) -> Option<Entry> {
        let id = node.id_str();
        if self.excluded.contains(id) {
            return None;
        }
        let (bounds, kind, mover) = match (node, node.children()) {
            (PenNode::Ref(reference), _) => {
                // Not one that moves along: it never comes under the node.
                if mover.is_some() || self.selected.contains_key(id) {
                    return None;
                }
                let component = reference.target.as_str();
                let state = self.state;
                let slotted = *self
                    .slotted
                    .entry(component)
                    .or_insert_with(|| state.component_has_slots(component));
                if !slotted {
                    return None;
                }
                let kind = EntryKind::Instance {
                    component: component.to_string(),
                    slots: OnceCell::new(),
                };
                (visible_bounds(self.scene.get(id)?), kind, None)
            }
            (_, Some(children)) => {
                let scene = *self.scene.get(id)?;
                let mover = mover.or_else(|| self.mover(id, scene));
                let flex = auto_layout_direction(node);
                let flex_children = match flex {
                    Some(_) => children.iter().filter_map(|c| self.flex_child(c)).collect(),
                    None => Vec::new(),
                };
                let kind = EntryKind::Container {
                    flex,
                    flex_children,
                    entries: self.entries(children, mover),
                };
                (scene.bounds, kind, mover)
            }
            _ => return None,
        };
        Some(Entry {
            id: NodeId::new(id),
            bounds,
            mover,
            kind,
        })
    }

    fn mover(&mut self, id: &str, scene: &SceneNode) -> Option<usize> {
        let scene_path = self.selected.get(id)?.clone();
        self.movers.push(Mover {
            scene_path,
            origin: scene.bounds.origin,
        });
        Some(self.movers.len() - 1)
    }

    fn flex_child(&self, child: &PenNode) -> Option<(NodeId, Rect)> {
        let scene = self.scene.get(child.id_str())?;
        Some((NodeId::new(child.id_str()), scene.aggregate_bounds()))
    }
}

/// The dragged node's place in the tree and what may not hold it.
#[derive(Debug)]
struct DraggedNode {
    id: NodeId,
    parent: Option<NodeId>,
    index: usize,
    parent_flex: Option<FlexDirection>,
    scene_path: Vec<usize>,
    /// Its own subtree.
    subtree: HashSet<String>,
    /// Every component it shows, when it is an instance: none of them may
    /// hold it, and nothing else fills a slot.
    shows: Option<HashSet<String>>,
}

impl DraggedNode {
    fn find(state: &EditorState, scene: &LayoutScene, id: &NodeId) -> Option<Self> {
        let nodes = state.active_children();
        let node = de_editor_core::walkers::find_node(nodes, id)?;
        let (parent, index) = de_editor_core::walkers::find_parent_and_index(nodes, id)?;
        let parent_flex = parent
            .as_ref()
            .and_then(|parent| de_editor_core::walkers::find_node(nodes, parent))
            .and_then(auto_layout_direction);
        let mut scene_path = Vec::new();
        if !find_scene_path(&scene.active_page()?.children, id.as_str(), &mut scene_path) {
            return None;
        }
        let mut subtree = HashSet::new();
        collect_subtree_ids(node, &mut subtree);
        Some(Self {
            id: id.clone(),
            parent,
            index,
            parent_flex,
            scene_path,
            subtree,
            shows: state.components_dropped_with(node),
        })
    }
}

/// A [`CanvasDropCache`]'s answer for one dragged node.
#[derive(Clone, Copy)]
pub(super) struct CanvasDropIndex<'a> {
    page: &'a PageIndex,
    dragged: &'a DraggedNode,
}

/// The container or slot under the dragged node.
struct Hit<'a> {
    entry: &'a Entry,
    slot: Option<&'a IndexedSlot>,
    /// How far the entry has moved since it was indexed.
    shift: Point2D,
}

impl<'a> CanvasDropIndex<'a> {
    pub(super) fn current_parent(&self) -> Option<&'a NodeId> {
        self.dragged.parent.as_ref()
    }

    pub(super) fn current_index(&self) -> usize {
        self.dragged.index
    }

    /// Where the node would land if it were released now.
    pub(super) fn plan(
        &self,
        state: &EditorState,
        scene: &LayoutScene,
        total_dx: f64,
        total_dy: f64,
    ) -> Option<DragCommitPlan> {
        let roots = &scene.active_page()?.children;
        let mut bounds = scene_node_at_path(roots, &self.dragged.scene_path)?.aggregate_bounds();
        if self.dragged.parent_flex.is_some() {
            // Flex children never doc-translate during the drag: the
            // accumulated cursor delta is where the user dropped them.
            bounds.origin.x += total_dx as f32;
            bounds.origin.y += total_dy as f32;
        }
        let center = Point2D::new(
            bounds.origin.x + bounds.size.x / 2.0,
            bounds.origin.y + bounds.size.y / 2.0,
        );
        let search = Search {
            index: *self,
            state,
            scene,
            shifts: self.shifts(roots),
            center,
        };
        let hit = search.deepest(&self.page.entries, true);
        let mut indicator = None;
        let target = if let Some(hit) = hit {
            let (flex, siblings, own) = self.layout_of(&hit);
            let same_parent = hit.slot.is_none() && self.current_parent() == Some(&hit.entry.id);
            if same_parent && flex.is_none() {
                None
            } else {
                let own = shifted(own, hit.shift);
                let (index, insertion) = match flex {
                    Some(direction) => flex_insert_preview(own, &siblings, bounds, direction),
                    None => (0, None),
                };
                indicator = Some(CanvasDropIndicator {
                    ghost: overlay_rect(bounds),
                    target: Some(overlay_rect(own)),
                    insertion,
                });
                Some(match hit.slot {
                    Some(slot) => DragDropTarget::Slot(SlotDrop {
                        instance_id: hit.entry.id.clone(),
                        slot: slot.name.clone(),
                        index,
                        x: (bounds.origin.x - own.origin.x) as f64,
                        y: (bounds.origin.y - own.origin.y) as f64,
                    }),
                    None => DragDropTarget::Container {
                        parent_id: hit.entry.id.clone(),
                        parent_abs_x: own.origin.x as f64,
                        parent_abs_y: own.origin.y as f64,
                        index,
                    },
                })
            }
        } else if self.dragged.parent.is_some() {
            indicator = Some(CanvasDropIndicator {
                ghost: overlay_rect(bounds),
                target: None,
                insertion: None,
            });
            Some(DragDropTarget::PageRoot { index: 0 })
        } else {
            None
        };
        Some(DragCommitPlan {
            target,
            dropped_bounds: bounds,
            indicator,
        })
    }

    /// How far each mover has come since the page was indexed.
    fn shifts(&self, roots: &[SceneNode]) -> Vec<Point2D> {
        let zero = Point2D::new(0.0, 0.0);
        let moved = |mover: &Mover| match scene_node_at_path(roots, &mover.scene_path) {
            Some(node) => Point2D::new(
                node.bounds.origin.x - mover.origin.x,
                node.bounds.origin.y - mover.origin.y,
            ),
            None => zero,
        };
        self.page.movers.iter().map(moved).collect()
    }

    /// The hit's layout: its direction, its other children's boxes in order
    /// (as shown now) and its own box as indexed.
    fn layout_of(&self, hit: &Hit<'_>) -> (Option<FlexDirection>, Vec<Rect>, Rect) {
        if let Some(slot) = hit.slot {
            return (slot.flex, slot.content.clone(), slot.bounds);
        }
        let EntryKind::Container {
            flex,
            flex_children,
            ..
        } = &hit.entry.kind
        else {
            return (None, Vec::new(), hit.entry.bounds);
        };
        let siblings = flex_children
            .iter()
            .filter(|(id, _)| *id != self.dragged.id)
            .map(|(_, bounds)| shifted(*bounds, hit.shift))
            .collect();
        (*flex, siblings, hit.entry.bounds)
    }
}

/// One look for the entry under the dragged node's centre.
struct Search<'a, 's> {
    index: CanvasDropIndex<'a>,
    state: &'s EditorState,
    scene: &'s LayoutScene,
    shifts: Vec<Point2D>,
    center: Point2D,
}

impl<'a> Search<'a, '_> {
    /// `open`: no component around may refuse the dragged instance.
    fn deepest(&self, entries: &'a [Entry], open: bool) -> Option<Hit<'a>> {
        let dragged = self.index.dragged;
        let mut hit = None;
        for entry in entries {
            let shift = entry
                .mover
                .map_or(Point2D::new(0.0, 0.0), |mover| self.shifts[mover]);
            if !rect_contains(shifted(entry.bounds, shift), self.center)
                || dragged.subtree.contains(entry.id.as_str())
            {
                continue;
            }
            match &entry.kind {
                EntryKind::Container { entries, .. } => {
                    let open = open
                        && dragged
                            .shows
                            .as_ref()
                            .is_some_and(|shown| !shown.contains(entry.id.as_str()));
                    hit = self.deepest(entries, open).or(Some(Hit {
                        entry,
                        slot: None,
                        shift,
                    }));
                }
                EntryKind::Instance { component, slots } => {
                    let Some(shown) = dragged.shows.as_ref().filter(|_| open) else {
                        continue;
                    };
                    if shown.contains(component) {
                        continue;
                    }
                    let slots = slots.get_or_init(|| self.slots_of(&entry.id));
                    let under = slots.iter().rev().find(|slot| {
                        rect_contains(slot.bounds, self.center)
                            && slot.components.iter().all(|c| !shown.contains(c))
                    });
                    if under.is_some() {
                        hit = Some(Hit {
                            entry,
                            slot: under,
                            shift,
                        });
                    }
                }
            }
        }
        hit
    }

    /// The slot frames instance `id` shows, with their boxes.
    fn slots_of(&self, id: &NodeId) -> Vec<IndexedSlot> {
        let nodes = self.state.active_children();
        let instance = de_editor_core::walkers::find_node(nodes, id);
        let shown = self
            .scene
            .active_page()
            .and_then(|page| page.find(id.as_str()));
        let (Some(instance), Some(shown)) = (instance, shown) else {
            return Vec::new();
        };
        self.state
            .slot_drop_frames(instance)
            .into_iter()
            .filter_map(|frame| {
                let scene = shown.find(frame.anchor.as_str())?;
                let bounds = scene.bounds;
                // Content without a box (hidden, or dropped a moment ago)
                // still counts, ahead of the drop, so the index stays the
                // slot's own.
                let boxless = Rect {
                    origin: bounds.origin,
                    size: Point2D::new(0.0, 0.0),
                };
                let boxes: HashMap<&str, Rect> = scene
                    .children
                    .iter()
                    .map(|child| (child.id.as_str(), child.aggregate_bounds()))
                    .collect();
                Some(IndexedSlot {
                    name: frame.slot,
                    bounds,
                    flex: frame.direction,
                    content: frame
                        .content
                        .iter()
                        .map(|id| *boxes.get(id.as_str()).unwrap_or(&boxless))
                        .collect(),
                    components: frame.components,
                })
            })
            .collect()
    }
}

/// The box `node` and everything in it covers.
fn visible_bounds(node: &SceneNode) -> Rect {
    let mut all = node.aggregate_bounds();
    for child in &node.children {
        let inner = visible_bounds(child);
        let right = (all.origin.x + all.size.x).max(inner.origin.x + inner.size.x);
        let bottom = (all.origin.y + all.size.y).max(inner.origin.y + inner.size.y);
        all.origin.x = all.origin.x.min(inner.origin.x);
        all.origin.y = all.origin.y.min(inner.origin.y);
        all.size.x = right - all.origin.x;
        all.size.y = bottom - all.origin.y;
    }
    all
}

fn shifted(rect: Rect, by: Point2D) -> Rect {
    Rect {
        origin: Point2D::new(rect.origin.x + by.x, rect.origin.y + by.y),
        size: rect.size,
    }
}

fn find_scene_path(nodes: &[SceneNode], id: &str, path: &mut Vec<usize>) -> bool {
    for (index, node) in nodes.iter().enumerate() {
        path.push(index);
        if node.id == id || find_scene_path(&node.children, id, path) {
            return true;
        }
        path.pop();
    }
    false
}

fn scene_node_at_path<'a>(nodes: &'a [SceneNode], path: &[usize]) -> Option<&'a SceneNode> {
    let (&index, rest) = path.split_first()?;
    let node = nodes.get(index)?;
    if rest.is_empty() {
        Some(node)
    } else {
        scene_node_at_path(&node.children, rest)
    }
}

fn collect_subtree_ids(node: &PenNode, out: &mut HashSet<String>) {
    out.insert(node.id_str().to_string());
    for child in node.children().into_iter().flatten() {
        collect_subtree_ids(child, out);
    }
}

fn flex_insert_preview(
    parent: Rect,
    siblings: &[Rect],
    dragged_bounds: Rect,
    direction: FlexDirection,
) -> (usize, Option<CanvasOverlayLine>) {
    if direction == FlexDirection::Flow {
        return super::drag_flow_reading::reading_order_insert(siblings, dragged_bounds);
    }
    let vertical = matches!(direction, FlexDirection::Vertical);
    let drag_mid = if vertical {
        dragged_bounds.origin.y + dragged_bounds.size.y / 2.0
    } else {
        dragged_bounds.origin.x + dragged_bounds.size.x / 2.0
    };
    let mut index = siblings.len();
    for (position, bounds) in siblings.iter().copied().enumerate() {
        let mid = if vertical {
            bounds.origin.y + bounds.size.y / 2.0
        } else {
            bounds.origin.x + bounds.size.x / 2.0
        };
        if drag_mid < mid {
            index = position;
            break;
        }
    }
    (index, insertion_line(parent, siblings, index, vertical))
}

fn insertion_line(
    parent_bounds: Rect,
    siblings: &[Rect],
    index: usize,
    vertical: bool,
) -> Option<CanvasOverlayLine> {
    let inset = 8.0_f32.min(parent_bounds.size.x.max(parent_bounds.size.y) / 4.0);
    if vertical {
        let y = if siblings.is_empty() {
            parent_bounds.origin.y + parent_bounds.size.y / 2.0
        } else if index == 0 {
            siblings[0].origin.y
        } else if index >= siblings.len() {
            let last = siblings[siblings.len() - 1];
            last.origin.y + last.size.y
        } else {
            let previous = siblings[index - 1];
            let next = siblings[index];
            (previous.origin.y + previous.size.y + next.origin.y) / 2.0
        };
        Some(CanvasOverlayLine::new(
            (parent_bounds.origin.x + inset) as f64,
            y as f64,
            (parent_bounds.origin.x + parent_bounds.size.x - inset) as f64,
            y as f64,
        ))
    } else {
        let x = if siblings.is_empty() {
            parent_bounds.origin.x + parent_bounds.size.x / 2.0
        } else if index == 0 {
            siblings[0].origin.x
        } else if index >= siblings.len() {
            let last = siblings[siblings.len() - 1];
            last.origin.x + last.size.x
        } else {
            let previous = siblings[index - 1];
            let next = siblings[index];
            (previous.origin.x + previous.size.x + next.origin.x) / 2.0
        };
        Some(CanvasOverlayLine::new(
            x as f64,
            (parent_bounds.origin.y + inset) as f64,
            x as f64,
            (parent_bounds.origin.y + parent_bounds.size.y - inset) as f64,
        ))
    }
}

fn rect_contains(rect: Rect, point: Point2D) -> bool {
    point.x >= rect.origin.x
        && point.x <= rect.origin.x + rect.size.x
        && point.y >= rect.origin.y
        && point.y <= rect.origin.y + rect.size.y
}

fn overlay_rect(rect: Rect) -> CanvasOverlayRect {
    CanvasOverlayRect::new(
        rect.origin.x as f64,
        rect.origin.y as f64,
        rect.size.x as f64,
        rect.size.y as f64,
    )
}
