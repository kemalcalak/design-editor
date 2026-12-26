//! Editor v3 (#86): the panels float as cards over a full-bleed canvas.
//!
//! The canvas fills the window and never resizes when a panel opens, so
//! artboards stay where they are. The left panel (Agent / Layers /
//! Components / Images) is a card inset from the window's left edge, the
//! properties panel a card on the right that shows only with a selection.
//! The panel toggle is the tool rail's first button and moves into the left
//! card's tab row when that opens. Opening the card slides it in from the left
//! while the rail slides right by the card's width — every rect here reads the one [`panel_reveal`]
//! progress, so paint and hit-test can never disagree mid-motion.

use de_editor_core::chrome_metrics::CHROME_PILL_HEIGHT;
use de_editor_core::EditorState;

use crate::theme::Theme;
use crate::widgets::host_canvas_geometry::{workspace_docked, CHROME_INSET_TOP, STATUS_INSET};
pub use crate::widgets::properties_card::{over_right_card, right_card_surface};
use crate::widgets::{SlidesPanelTabs, STATUS_BAR_HEIGHT};
use crate::{Point2D, Rect, RenderBackend};

/// Gap between a floating card and the window edge it sits against.
pub const CARD_INSET: f32 = 12.0;
/// Corner radius of the floating cards.
pub const CARD_RADIUS: f32 = 12.0;
/// Gap between the open left card and the toggle / tool rail beside it.
pub const CARD_GAP: f32 = 8.0;
/// Gap under the chrome row before a card starts, and over the zoom pill
/// after one ends.
const ROW_GAP: f32 = 8.0;
/// Both cards and the tool rail start under the pills.
pub const CARD_TOP: f32 = CHROME_INSET_TOP + CHROME_PILL_HEIGHT + ROW_GAP;

/// How far the left card is open, `0.0` (shut) ..= `1.0` (open). Settled
/// state follows `sidebar_open`; while the panel motion runs it is the
/// eased progress the hosts' frame bookkeeping stored.
pub fn panel_reveal(state: &EditorState) -> f32 {
    state.editor_ui.panel_reveal()
}

/// Whether any part of the left card is on screen: it is open or still
/// sliding shut, and nothing hides it (the workspace dock owns the left
/// column; Preview hides the editing cards over its full-bleed stage).
/// The one answer both hosts' paint and input read.
pub fn left_card_on_screen(state: &EditorState) -> bool {
    let ui = &state.editor_ui;
    !workspace_docked(state) && !ui.preview.mode && (ui.sidebar_open || ui.panel_motion_active())
}

/// Whether the properties card is on screen: something to inspect, and
/// not hidden by the workspace dock or Preview.
pub fn right_card_on_screen(state: &EditorState) -> bool {
    !workspace_docked(state) && !state.editor_ui.preview.mode && state.right_rail_visible()
}

/// Open / close the left panel with its motion — the toggle, ⌘\ and
/// File ▸ Show / Hide panel all land here. Refused (returns `false`)
/// while the workspace dock owns the column or Preview hides the panels.
pub fn toggle_panel(state: &mut EditorState, now_ms: u64) -> bool {
    if workspace_docked(state) || state.editor_ui.preview.mode {
        return false;
    }
    state.editor_ui.toggle_panel_animated(now_ms);
    true
}

/// How far the left card is slid out of view, in px: its own width plus
/// the inset when shut, `0` when open.
fn left_card_slide(state: &EditorState) -> f32 {
    (state.editor_ui.layer_panel_width + CARD_INSET) * (1.0 - panel_reveal(state))
}

/// The left card. Callers gate on [`left_card_on_screen`] (or
/// `sidebar_open` for input) — this returns the rect it WOULD occupy at
/// the current reveal.
pub fn left_card_rect(state: &EditorState, viewport_h: f32) -> Rect {
    Rect::xywh(
        CARD_INSET - left_card_slide(state),
        CARD_TOP,
        state.editor_ui.layer_panel_width,
        (viewport_h - CARD_TOP - CARD_INSET).max(0.0),
    )
}

/// Left edge of the tool rail: beside the card when it
/// is open, at the window inset when it is shut.
pub fn tool_column_x(state: &EditorState) -> f32 {
    let open = state.editor_ui.layer_panel_width + CARD_GAP;
    CARD_INSET + open * panel_reveal(state)
}

/// The one control that opens and shuts the left panel: the tool rail's
/// first button while the panel is shut, and once it shows, the close button
/// that ends its tab row. It rides the card, so it is never in two places.
pub fn panel_toggle_rect(state: &EditorState) -> Rect {
    if panel_reveal(state) > 0.0 {
        // The height plays no part in the row's place.
        return SlidesPanelTabs::close_button(
            left_card_rect(state, 0.0),
            state.editor_ui.chrome_density,
        );
    }
    let m = state.editor_ui.chrome_density.metrics();
    Rect::xywh(
        tool_column_x(state) + m.tool_rail_pad,
        CARD_TOP + m.tool_rail_pad,
        m.tool_button_size,
        m.tool_button_size,
    )
}

/// The properties panel's slot: from under the action pill down to just
/// above the zoom pill, so the zoom stays reachable with a selection. The
/// panel lays out, scrolls and hangs its menus in it; what is drawn, and
/// what covers the canvas, is [`right_card_surface`]. Callers gate on the
/// panel resolving for the selection.
pub fn right_card_rect(state: &EditorState, viewport_w: f32, viewport_h: f32) -> Rect {
    let width = state.editor_ui.property_panel_width;
    let floor = viewport_h - STATUS_INSET - STATUS_BAR_HEIGHT - ROW_GAP;
    Rect::xywh(
        viewport_w - width - CARD_INSET,
        CARD_TOP,
        width,
        (floor - CARD_TOP).max(0.0),
    )
}

/// Whether `point` lands on a floating card (or the toggle) — what the
/// canvas must never receive a press, hover or wheel through.
pub fn over_floating_card(
    state: &EditorState,
    viewport_w: f32,
    viewport_h: f32,
    point: Point2D,
) -> bool {
    if workspace_docked(state) {
        return false;
    }
    if left_card_rect(state, viewport_h).contains(point) && left_card_on_screen(state) {
        return true;
    }
    if !state.editor_ui.preview.mode && panel_toggle_rect(state).contains(point) {
        return true;
    }
    over_right_card(state, viewport_w, viewport_h, point)
}

/// The part of the canvas no settled panel covers: right of the tool
/// column (and the open left card), left of the properties card. "Fit"
/// frames content here so it is not born under a card; nothing else uses
/// it — opening or closing a panel never moves the camera.
pub fn uncovered_canvas_rect(state: &EditorState, viewport_w: f32, viewport_h: f32) -> Rect {
    let (cx0, cy0, cw, ch) =
        crate::widgets::host_canvas_geometry::canvas_region(state, viewport_w, viewport_h);
    if workspace_docked(state) || state.editor_ui.preview.mode {
        return Rect::xywh(cx0, cy0, cw, ch);
    }
    let shown = |open: bool| if open { 1.0 } else { 0.0 };
    let left_card =
        (state.editor_ui.layer_panel_width + CARD_GAP) * shown(state.editor_ui.sidebar_open);
    let left =
        cx0 + CARD_INSET + left_card + state.editor_ui.chrome_density.metrics().tool_rail_width();
    let right = if state.right_rail_visible() {
        right_card_rect(state, viewport_w, viewport_h).origin.x
    } else {
        cx0 + cw
    };
    if right - left < cw * 0.25 {
        // Too narrow to be worth framing into; use the whole canvas.
        return Rect::xywh(cx0, cy0, cw, ch);
    }
    Rect::xywh(left, cy0, right - left, ch)
}

/// Fit `content` (document space) into [`uncovered_canvas_rect`].
pub fn fit_into_uncovered(
    state: &mut EditorState,
    content: Rect,
    viewport_w: f32,
    viewport_h: f32,
    padding: f32,
    max_zoom: f32,
) {
    let (cx0, cy0, _, _) =
        crate::widgets::host_canvas_geometry::canvas_region(state, viewport_w, viewport_h);
    let area = uncovered_canvas_rect(state, viewport_w, viewport_h);
    let viewport = &mut state.viewport;
    viewport.fit_to_with_max_zoom(content, area.size.x, area.size.y, padding, max_zoom);
    // `fit_to` centres in a canvas at the region's origin; shift that
    // centre onto the uncovered area's.
    viewport.pan_x += area.origin.x - cx0;
    viewport.pan_y += area.origin.y - cy0;
}

/// Paint a floating card: its ground, `body` clipped to the rounded
/// corners, then the hairline on top (so content that fills its rect
/// square never covers the border).
pub fn paint_card(
    backend: &mut dyn RenderBackend,
    theme: &Theme,
    rect: Rect,
    body: impl FnOnce(&mut dyn RenderBackend),
) {
    backend.fill_round_rect(rect, CARD_RADIUS, theme.card);
    backend.save();
    backend.clip_round_rect(rect, CARD_RADIUS);
    body(&mut *backend);
    backend.restore();
    backend.stroke_round_rect(rect, CARD_RADIUS, theme.border, 1.0);
}

#[cfg(test)]
#[path = "floating_panels_tests.rs"]
mod tests;
