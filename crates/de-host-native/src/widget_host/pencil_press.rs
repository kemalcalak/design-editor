//! Pencil (freehand) tool arms (#88): press starts a stroke, cursor moves
//! record samples, release fits them into one path node. The stroke state
//! and the fit live in `de_editor_core::pencil`; this file only feeds it
//! canvas points.

use super::WidgetHostNative;
use de_editor_ui::widgets::host_canvas_geometry as canvas_geometry;
use de_editor_ui::Point2D;

impl WidgetHostNative {
    /// The pressure a pen or touch reports now (`None` for a mouse or
    /// when it lifts): the Pencil records it with each sample (#389).
    pub fn set_pointer_pressure(&mut self, pressure: Option<f32>) {
        self.editor_state.set_pointer_pressure(pressure);
    }

    /// Canvas press with the Pencil active — always consumes.
    pub(in crate::widget_host) fn apply_pencil_press(&mut self, doc_point: Point2D) -> bool {
        self.editor_state.begin_pencil_stroke(doc_point);
        self.mark_dirty();
        true
    }

    /// Cursor move while a stroke is being drawn. `None` when no stroke
    /// runs, so the move falls through to the other drag tiers.
    pub(in crate::widget_host) fn apply_pencil_cursor_move(
        &mut self,
        x: f32,
        y: f32,
    ) -> Option<bool> {
        if !self.editor_state.pencil_stroke_active() {
            return None;
        }
        let doc = canvas_geometry::canvas_doc_point_unclamped(&self.editor_state, x, y);
        if self.editor_state.extend_pencil_stroke(doc) {
            self.mark_dirty();
        }
        Some(true)
    }

    /// Release ends the stroke and commits the fitted path (one undo
    /// step). False when no stroke was running.
    pub(in crate::widget_host) fn apply_pencil_release(&mut self) -> bool {
        if !self.editor_state.pencil_stroke_active() {
            return false;
        }
        let _ = self
            .editor_state
            .finish_pencil_stroke(&mut self.next_node_id);
        self.mark_dirty();
        true
    }
}
