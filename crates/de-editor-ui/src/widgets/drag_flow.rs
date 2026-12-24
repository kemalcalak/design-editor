//! Canvas node-drag flow shared by the native and web widget hosts.
//!
//! The two hosts' `widget_host/canvas_select_drag.rs` and
//! `widget_host/node_drag.rs` twins used to carry this whole
//! read-plan / mutate / preview pipeline as a verbatim copy-paste run.
//! Everything below reads the layout scene and mutates `EditorState`
//! only, so it stays wasm32-clean; the hosts keep the platform tail
//! (`refresh_layout_scene`, `scene_cache.invalidate`, `mark_dirty`,
//! layout transitions, drag-state bookkeeping) in thin wrappers.

use de_editor_core::drag_mutators::DragDropTarget;
use de_editor_core::editor_ui_state::CanvasDropIndicator;
use de_editor_core::{EditorState, NodeId};

use crate::layout_scene::LayoutScene;
use crate::Rect;

pub use super::drag_flow_index::{
    build_canvas_drop_index, plan_drag_commit_indexed, CanvasDropIndex,
};

/// Read-phase summary of one dragged node — collected before any
/// mutation so no document / scene borrow survives into the mutators.
pub struct DragCommitPlan {
    /// Where the node should land, or `None` when the drop is a no-op.
    pub target: Option<DragDropTarget>,
    /// Absolute bounds the node occupies at the drop point.
    pub dropped_bounds: Rect,
    /// Ghost / target / insertion overlay for the live drop preview.
    pub indicator: Option<CanvasDropIndicator>,
}

/// Result of one live-preview step on a single-selection drag.
pub struct LiveDragPreview {
    /// The preview reordered / reparented the tree.
    pub mutated: bool,
    /// Bounds the drag overlay should ghost at, when the node stayed
    /// inside its current auto-layout parent.
    pub overlay_bounds: Option<Rect>,
    /// Scene snapshot captured only when the preview is about to mutate
    /// the document. Hosts use it to animate sibling reflow.
    pub before_scene: Option<LayoutScene>,
}

/// Read phase — gather everything the commit needs as owned data.
///
/// `total_dx` / `total_dy` are the gesture's net doc-space travel since
/// the press; flex children never doc-translate during a drag, so that
/// delta is the only record of where the user dropped them.
pub fn plan_drag_commit(
    state: &EditorState,
    scene: &LayoutScene,
    id: &NodeId,
    total_dx: f64,
    total_dy: f64,
    excluded_ids: &[NodeId],
) -> Option<DragCommitPlan> {
    let index = build_canvas_drop_index(state, scene, id, excluded_ids)?;
    plan_drag_commit_indexed(scene, &index, total_dx, total_dy)
}

/// Mutation phase — apply the planned reparent / reorder.
pub fn apply_drag_commit(state: &mut EditorState, id: &NodeId, plan: DragCommitPlan) -> bool {
    let Some(target) = plan.target else {
        return false;
    };
    let bounds = plan.dropped_bounds;
    state.move_node_to_drop_target(
        id,
        target,
        bounds.origin.x as f64,
        bounds.origin.y as f64,
        bounds.size.x as f64,
        bounds.size.y as f64,
    )
}

/// Release commit for the whole selection: a node dropped into another
/// container reparents there; a node dropped outside every container
/// becomes a page root; a child dropped within an auto-layout parent
/// re-inserts at the midpoint-derived sibling index. Free-layout
/// children were already translated live.
///
/// Returns `true` when the tree changed — the caller then invalidates
/// its scene cache (the drag snapshot already consumed this gesture's
/// document revision) and repaints.
pub fn commit_node_drag(
    state: &mut EditorState,
    scene: &LayoutScene,
    total_dx: f64,
    total_dy: f64,
    excluded_ids: &[NodeId],
) -> bool {
    let ids = state.selection.set.clone();
    let mut mutated = false;
    for id in &ids {
        let Some(plan) = plan_drag_commit(state, scene, id, total_dx, total_dy, excluded_ids)
        else {
            continue;
        };
        mutated |= apply_drag_commit(state, id, plan);
    }
    mutated
}

/// Recompute the drop indicator for the anchor node without mutating
/// the tree (the multi-selection preview path).
pub fn refresh_drop_indicator(
    state: &mut EditorState,
    scene: &LayoutScene,
    total_dx: f64,
    total_dy: f64,
    excluded_ids: &[NodeId],
) {
    let id = state.selection.anchor.clone();
    let next = if id.is_real() {
        plan_drag_commit(state, scene, &id, total_dx, total_dy, excluded_ids)
            .and_then(|plan| plan.indicator)
    } else {
        None
    };
    if state.editor_ui.canvas_drop_indicator != next {
        state.editor_ui.canvas_drop_indicator = next;
    }
}

/// Single-selection live preview: reorder inside the current
/// auto-layout parent as the cursor travels, lift a node out of its
/// parent as soon as it leaves, and otherwise only paint the indicator.
///
/// `None` means the node has no plan at all — the indicator was
/// cleared and the caller must leave its overlay bounds untouched.
pub fn apply_live_drag_preview(
    state: &mut EditorState,
    scene: &LayoutScene,
    id: &NodeId,
    total_dx: f64,
    total_dy: f64,
    excluded_ids: &[NodeId],
) -> Option<LiveDragPreview> {
    let Some(plan) = plan_drag_commit(state, scene, id, total_dx, total_dy, excluded_ids) else {
        state.editor_ui.canvas_drop_indicator = None;
        return None;
    };
    let (current_parent, current_index) =
        de_editor_core::walkers::find_parent_and_index(state.active_children(), id)?;
    Some(apply_live_drag_preview_plan(
        state,
        scene,
        id,
        current_parent,
        current_index,
        plan,
    ))
}

/// Single-selection live preview backed by a gesture-scoped drop index.
pub fn apply_live_drag_preview_indexed(
    state: &mut EditorState,
    scene: &LayoutScene,
    index: &CanvasDropIndex,
    id: &NodeId,
    total_dx: f64,
    total_dy: f64,
) -> Option<LiveDragPreview> {
    let Some(plan) = plan_drag_commit_indexed(scene, index, total_dx, total_dy) else {
        state.editor_ui.canvas_drop_indicator = None;
        return None;
    };
    Some(apply_live_drag_preview_plan(
        state,
        scene,
        id,
        index.current_parent().cloned(),
        index.current_index(),
        plan,
    ))
}

fn apply_live_drag_preview_plan(
    state: &mut EditorState,
    scene: &LayoutScene,
    id: &NodeId,
    current_parent: Option<NodeId>,
    current_index: usize,
    plan: DragCommitPlan,
) -> LiveDragPreview {
    let bounds = plan.dropped_bounds;
    let planned_indicator = plan.indicator.clone();
    let mut indicator = None;
    let mut mutated = false;
    let mut overlay_bounds = None;
    let mut before_scene = None;
    if let Some(target) = plan.target.clone() {
        match target {
            DragDropTarget::Container {
                ref parent_id,
                index,
                ..
            } if current_parent.as_ref() == Some(parent_id) => {
                overlay_bounds = Some(bounds);
                if current_index != index {
                    before_scene = Some(scene.clone());
                    mutated |= apply_drag_commit(state, id, plan);
                }
            }
            DragDropTarget::PageRoot { .. } if current_parent.is_some() => {
                before_scene = Some(scene.clone());
                mutated |= apply_drag_commit(state, id, plan);
            }
            DragDropTarget::Container { .. } | DragDropTarget::Slot(_)
                if current_parent.is_some() =>
            {
                before_scene = Some(scene.clone());
                mutated |= state.move_node_to_drop_target(
                    id,
                    DragDropTarget::PageRoot { index: 0 },
                    bounds.origin.x as f64,
                    bounds.origin.y as f64,
                    bounds.size.x as f64,
                    bounds.size.y as f64,
                );
                indicator = planned_indicator;
            }
            _ => {
                indicator = planned_indicator;
            }
        }
    }
    if state.editor_ui.canvas_drop_indicator != indicator {
        state.editor_ui.canvas_drop_indicator = indicator;
    }
    LiveDragPreview {
        mutated,
        overlay_bounds,
        before_scene,
    }
}

/// Scene ids the incremental drag patch may translate: exactly what
/// `translate_selected` moved in the document — editable nodes only
/// (locked / hidden are skipped there) and not flex-flow children
/// (positioned by their parent). Otherwise the scene would drift nodes
/// the doc never moved, then snap back on the release-time
/// reconversion.
pub fn drag_scene_translate_ids(state: &EditorState) -> Vec<String> {
    let children = state.active_children();
    state
        .selection
        .set
        .iter()
        .filter(|id| {
            state.is_editable(id) && !de_editor_core::walkers::is_flow_child_of_flex(children, id)
        })
        .map(|id| id.as_str().to_string())
        .collect()
}
