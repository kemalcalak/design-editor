//! The canvas region — the single source of truth for canvas-relative
//! coordinates — plus the hit-tests that must derive from it.
//!
//! Per `crates/CLAUDE.md`'s coordinate invariant, EVERY input path that
//! reasons about the canvas MUST derive its rects from
//! [`canvas_region`]; reusing `LAYER_PANEL_WIDTH` directly is the
//! documented bug (paint collapses `canvas_left` to 0 when the sidebar
//! is closed). Both hosts previously carried byte-identical copies of
//! this math in `widget_host/geometry.rs`, which is exactly the shape of
//! drift the invariant is meant to prevent — so it lives here and each
//! host keeps a thin forwarding method.

use crate::widgets::label_widths::LabelWidths;
use de_editor_core::chrome_metrics::ChromeMetrics;
use de_editor_core::host_drag_state::{AnchorDragTarget, MarqueeDragState};
use de_editor_core::EditorState;

use crate::layout_scene::LayoutScene;
use crate::widgets::canvas_actions::{CanvasActions, CanvasActionsLayout};
use crate::widgets::file_pill::{FilePill, FilePillLayout};
use crate::widgets::floating_panels;
use crate::widgets::slides_panel_flow;
use crate::widgets::window_strip::{
    window_controls_inset, WINDOW_CONTROLS_AVAILABLE, WINDOW_STRIP_H,
};
use crate::widgets::{STATUS_BAR_HEIGHT, STATUS_BAR_WIDTH};
use crate::{Point2D, Rect};

/// Breathing room between the floating chrome and the canvas edges, so
/// the pills don't visually touch it (per the 2026-05-10 user note that
/// asked for a little vertical spacing under the chat pill).
pub const AICHAT_INSET_BOTTOM: f32 = 12.0;
pub const AICHAT_INSET_LEFT: f32 = 12.0;
pub const TOOLBAR_INSET_X: f32 = 12.0;
/// Top clearance for the floating column under the file pill, which owns
/// the canvas's top-left corner: the tool rail never rises above it, and
/// the Variables panel opening beside the rail starts here.
pub const TOOLBAR_INSET_Y: f32 = floating_panels::CARD_TOP;
/// Inset of the file pill and the canvas action group from the canvas's
/// top edge and its left / right edges.
pub const CHROME_INSET_TOP: f32 = 12.0;
pub const CHROME_INSET_X: f32 = 12.0;
/// Minimum gap between the file pill and the action group before the
/// pill gives way on a narrow canvas.
const CHROME_MIN_GAP: f32 = 8.0;
pub const STATUS_INSET: f32 = 12.0;
/// Below this the canvas cannot hold the card at all.
const AI_CHAT_MINIMIZED_MIN_WIDTH_REF: f32 = 240.0;

/// Placement of the minimized AI chat bar inside the canvas region
/// `(cx0, cy0, cw, ch)`.
///
/// **Minimizing changes the panel's height, never its width.** `width` is
/// the expanded panel's width, resolved by the host from the one source it
/// uses for the expanded rect too, and `panel_position` is the position a
/// drag left behind. Both are threaded through so the bar's left and right
/// edges land exactly where the expanded panel's did — the bar used to
/// carry a width constant of its own, which is why collapsing a resized
/// panel visibly jumped its edges inward.
///
/// Vertically the bar still hugs the canvas floor: a minimized panel is a
/// dock, not a floating window, so it drops the top half of the anchor and
/// the y of a dragged position. Returns `None` when the canvas cannot hold
/// the narrowest bar, matching the expanded panel's "too small to place"
/// contract.
pub fn minimized_chat_bar_rect(
    anchor: de_editor_core::ChatAnchor,
    width: f32,
    panel_position: Option<(f32, f32)>,
    cx0: f32,
    cy0: f32,
    cw: f32,
    ch: f32,
) -> Option<Rect> {
    use crate::widgets::{AI_CHAT_MINIMIZED_HEIGHT, AI_CHAT_MINIMIZED_MIN_WIDTH};
    use de_editor_core::ChatAnchor;

    let available_w = cw - AICHAT_INSET_LEFT - AICHAT_INSET_BOTTOM;
    let bar_w = width.min(available_w);
    if bar_w < AI_CHAT_MINIMIZED_MIN_WIDTH || ch <= AI_CHAT_MINIMIZED_HEIGHT + 16.0 {
        return None;
    }
    let x = match panel_position {
        // The expanded panel sits wherever the drag left it, so the bar does
        // too — anything else slides sideways on collapse.
        Some((x, _)) if bar_w >= width => x,
        _ => match anchor {
            ChatAnchor::TopLeft | ChatAnchor::BottomLeft => cx0 + AICHAT_INSET_LEFT,
            ChatAnchor::TopRight | ChatAnchor::BottomRight => {
                cx0 + cw - bar_w - AICHAT_INSET_BOTTOM
            }
        },
    };
    Some(Rect {
        origin: Point2D::new(x, cy0 + ch - AI_CHAT_MINIMIZED_HEIGHT - AICHAT_INSET_BOTTOM),
        size: Point2D::new(bar_w, AI_CHAT_MINIMIZED_HEIGHT),
    })
}

/// Whether the generation workspace currently owns the layout: its
/// docked chat column IS the left panel (the rail's own tab row is not
/// shown while the workspace header/toolbar replace the floating chrome), and
/// the dock's open/width read the shared `sidebar_open` /
/// `layer_panel_width`.
pub fn workspace_docked(state: &EditorState) -> bool {
    state.editor_ui.workspace.visible
}

/// Where a column-pinned chat panel sits, when it is pinned at all.
///
/// ONE answer for the two columns that can own the chat — the
/// workspace's dock and the professional editor's Chat tab — resolved
/// here so `ai_chat_rect` on either host is a routing decision, never
/// a second copy of the geometry. That second copy is exactly how the
/// two left columns drifted apart before they were folded into one
/// panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PinnedChat {
    /// Pinned into the column at this rect.
    At(Rect),
    /// Pinned into a column that is currently closed — no chat at all.
    /// Distinct from "not pinned" so a pinned chat never falls back to
    /// its floating placement just because the panel was shut.
    Closed,
    /// The rail is showing another tab: only the composer appears, as a
    /// card docked at the canvas floor. Its height is the caller's to
    /// resolve (it depends on draft length, chips and focus), so this
    /// carries the card's left / bottom / width and the caller finishes
    /// it.
    Composer { x: f32, bottom: f32, width: f32 },
}

/// The pinned chat's placement, or `None` when the chat is not
/// column-pinned (it then keeps its ordinary floating geometry).
///
/// The workspace branch ignores the rail's tab: while the workspace is
/// up the dock IS the chat's home. The professional branch asks the
/// flow whether the Chat tab owns the rail, and the rect is the rail's
/// body below the tab row — the same subtraction the Layers tree's
/// rows start from.
///
/// When ANOTHER tab owns the rail the chat is simply not pinned, and
/// keeps its ordinary floating placement: the Chat tab is a new HOME
/// for the conversation, not a retirement of the floating panel, so
/// exactly one of the two shows at a time and nothing a user relies on
/// (drag, minimize, anchor) disappears with this change. Once the Chat
/// tab IS the home, though, shutting the rail or starting a
/// presentation means no chat at all — never a panel drifting back
/// over the canvas the user just cleared.
pub fn pinned_chat(state: &EditorState, viewport_w: f32, viewport_h: f32) -> Option<PinnedChat> {
    let ui = &state.editor_ui;
    if ui.workspace.visible {
        return if ui.sidebar_open {
            Some(PinnedChat::At(Rect::xywh(
                0.0,
                de_editor_core::WORKSPACE_HEADER_H,
                ui.layer_panel_width,
                (viewport_h - de_editor_core::WORKSPACE_HEADER_H).max(0.0),
            )))
        } else {
            Some(PinnedChat::Closed)
        };
    }
    if ui.chat_composer_only() {
        return composer_pill(state, viewport_w, viewport_h);
    }
    if !slides_panel_flow::chat_tab_active(state) {
        return None;
    }
    if ui.preview.mode || !ui.sidebar_open {
        return Some(PinnedChat::Closed);
    }
    let panel = layer_panel_rect(state, viewport_h);
    Some(PinnedChat::At(slides_panel_flow::layers_content_rect(
        state, panel,
    )))
}

/// The composer pill (#86): centred at the bottom of the window, clear of
/// the left card, the properties card and the zoom pill. While the panel
/// motion runs on the Agent tab it travels between that spot and the left
/// card's composer slot, so the pill reads as growing into the panel; on
/// any other tab it just keeps clear of the sliding card.
fn composer_pill(state: &EditorState, viewport_w: f32, viewport_h: f32) -> Option<PinnedChat> {
    let (cx0, cy0, cw, ch) = canvas_region(state, viewport_w, viewport_h);
    // Room between the left card (at its current slide) or the window
    // edge, and the zoom pill or the properties card.
    let card_edge = floating_panels::left_card_on_screen(state).then(|| {
        let card = floating_panels::left_card_rect(state, viewport_h);
        card.origin.x + card.size.x + AICHAT_INSET_LEFT
    });
    let mut left_edge = card_edge.unwrap_or(0.0).max(cx0 + AICHAT_INSET_LEFT);
    // In a short window the tool rail reaches down to the pill and the bar
    // above it; the pill then starts beside the rail, not over its buttons.
    let sizes = state.editor_ui.chrome_density.metrics();
    let pill_bottom = cy0 + ch - AICHAT_INSET_BOTTOM;
    let pill_top = pill_bottom - sizes.composer_bar_height - sizes.composer_run_height;
    let rail = toolbar_rect_for(state, viewport_w, viewport_h);
    if rail.origin.y + rail.size.y > pill_top - AICHAT_INSET_LEFT {
        left_edge = left_edge.max(rail.origin.x + rail.size.x + AICHAT_INSET_LEFT);
    }
    let mut right_edge = cx0 + cw - STATUS_BAR_WIDTH - STATUS_INSET * 2.0;
    if state.right_rail_visible() {
        let card = floating_panels::right_card_rect(state, viewport_w, viewport_h);
        right_edge = right_edge.min(card.origin.x - AICHAT_INSET_LEFT);
    }
    let wanted = if state.chat.focused {
        sizes.composer_focus_width
    } else {
        sizes.composer_width
    };
    let width = wanted.min((right_edge - left_edge).max(0.0));
    if width < AI_CHAT_MINIMIZED_MIN_WIDTH_REF {
        return Some(PinnedChat::Closed);
    }
    let centred = cx0 + (cw - width) / 2.0;
    let pill_x = centred.clamp(left_edge, (right_edge - width).max(left_edge));
    if !state.editor_ui.panel_motion_active() || !slides_panel_flow::chat_tab_active(state) {
        return Some(PinnedChat::Composer {
            x: pill_x,
            bottom: pill_bottom,
            width,
        });
    }
    // Mid-motion with the Agent tab: lerp towards the card's composer
    // slot (its body's bottom edge, full body width).
    let card = floating_panels::left_card_rect(state, viewport_h);
    let slot_x = card.origin.x + COMPOSER_SLOT_INSET;
    let slot_w = (card.size.x - COMPOSER_SLOT_INSET * 2.0).max(0.0);
    let slot_bottom = card.origin.y + card.size.y - COMPOSER_SLOT_INSET;
    let t = floating_panels::panel_reveal(state);
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    Some(PinnedChat::Composer {
        x: lerp(pill_x, slot_x),
        bottom: lerp(pill_bottom, slot_bottom),
        width: lerp(width, slot_w),
    })
}

/// Inset of the left card's composer slot from the card's edges — where
/// the pinned chat draws its composer.
const COMPOSER_SLOT_INSET: f32 = 12.0;

/// Top-left of the canvas region in viewport-logical px. Editor v3 (#86):
/// the canvas is full-bleed — `(0, 0)` — and every panel floats over it,
/// so opening or closing one never moves the artboards. There is no
/// title bar (#30): the chrome floats over the canvas too.
///
/// While the workspace is docked, the canvas starts at the dock edge —
/// which is the LEFT PANEL's edge (`layer_panel_width`, 0 when the
/// panel is closed) — below the workspace header + toolbar.
pub fn canvas_origin(state: &EditorState) -> (f32, f32) {
    if workspace_docked(state) {
        let dock_x = if state.editor_ui.sidebar_open {
            state.editor_ui.layer_panel_width
        } else {
            0.0
        };
        return (
            dock_x,
            de_editor_core::WORKSPACE_HEADER_H + de_editor_core::WORKSPACE_TOOLBAR_H,
        );
    }
    (0.0, 0.0)
}

/// Canvas region `(x, y, w, h)` in viewport-logical px: the whole window
/// outside the workspace (#86 — the floating cards cover it, they do not
/// shrink it). While the workspace is docked, its dock and header
/// reserve the left / top and the presentation family's deck strip the
/// bottom; extents clamp at zero.
pub fn canvas_region(
    state: &EditorState,
    viewport_w: f32,
    viewport_h: f32,
) -> (f32, f32, f32, f32) {
    let (canvas_left, canvas_top) = canvas_origin(state);
    if workspace_docked(state) {
        let workspace = &state.editor_ui.workspace;
        let strip_h = if crate::widgets::workspace_surface::family_has_strip(workspace.family) {
            de_editor_core::WORKSPACE_DECK_STRIP_H
        } else {
            0.0
        };
        let canvas_w = (viewport_w - canvas_left).max(0.0);
        let canvas_h = (viewport_h - canvas_top - strip_h).max(0.0);
        return (canvas_left, canvas_top, canvas_w, canvas_h);
    }
    let canvas_w = (viewport_w - canvas_left).max(0.0);
    let canvas_h = (viewport_h - canvas_top).max(0.0);
    (canvas_left, canvas_top, canvas_w, canvas_h)
}

/// [`canvas_region`] as a `Rect` — the form the `CanvasViewport` paint
/// and the `AlignToolbar` placement both want.
pub fn canvas_rect(state: &EditorState, viewport_w: f32, viewport_h: f32) -> Rect {
    let (x, y, w, h) = canvas_region(state, viewport_w, viewport_h);
    Rect {
        origin: Point2D::new(x, y),
        size: Point2D::new(w, h),
    }
}

/// The left panel — the floating left card (#86). Callers gate on
/// `editor_ui.sidebar_open` themselves — this returns the rect the card
/// WOULD occupy at the current reveal. Its tab row, layer rows and pinned
/// chat all measure from here, so they slide with the card.
pub fn layer_panel_rect(state: &EditorState, viewport_h: f32) -> Rect {
    floating_panels::left_card_rect(state, viewport_h)
}

/// Whether the left rail is on screen showing `tab`'s body: the rail is
/// open, nothing hides it (the workspace dock, a presentation), and the
/// flow resolves `tab` as the one on show.
pub fn rail_tab_on_show(state: &EditorState, tab: de_editor_core::LeftPanelTab) -> bool {
    let ui = &state.editor_ui;
    ui.sidebar_open
        && !workspace_docked(state)
        && !ui.preview.mode
        && slides_panel_flow::body_tab(state) == tab
}

/// Whether the Components tab owns the rail's body this frame.
pub fn components_tab_on_show(state: &EditorState) -> bool {
    rail_tab_on_show(state, de_editor_core::LeftPanelTab::Components)
}

/// The rail's body below its tab row — what the tab on show paints into.
pub fn rail_body_rect(state: &EditorState, viewport_h: f32) -> Rect {
    slides_panel_flow::layers_content_rect(state, layer_panel_rect(state, viewport_h))
}

/// The properties panel — the floating right card (#86). Callers gate on
/// the panel actually resolving for the current selection — this
/// returns the rect it WOULD occupy.
pub fn property_panel_rect(state: &EditorState, viewport_w: f32, viewport_h: f32) -> Rect {
    floating_panels::right_card_rect(state, viewport_w, viewport_h)
}

/// Where the floating chrome sits for this frame. Each part is `None` when
/// it does not paint: neither while the generation workspace owns the
/// layout (it has its own header), the action group when the canvas is
/// narrower than the group, and the file pill when it would run into the
/// group — the group keeps Preview's Stop button reachable, so it wins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromeLayout {
    pub file_pill: Option<FilePillLayout>,
    pub actions: Option<CanvasActionsLayout>,
    /// The panel toggle (#86), on the tool rail or in the card; `None` in Preview,
    /// where the panels are hidden.
    pub panel_toggle: Option<Rect>,
}

pub fn chrome_layout(state: &EditorState, viewport_w: f32, viewport_h: f32) -> ChromeLayout {
    chrome_layout_with(state, viewport_w, viewport_h, &mut LabelWidths::cached())
}

/// [`chrome_layout`] measuring the pill's and the action group's labels
/// through `backend` where nothing measured them yet (#440). Paint calls
/// it, so every backend-less [`chrome_layout`] after it (press, hover,
/// tooltip, a11y) reads the widths it painted.
pub fn measured_chrome_layout(
    state: &EditorState,
    viewport_w: f32,
    viewport_h: f32,
    backend: &mut dyn crate::RenderBackend,
) -> ChromeLayout {
    chrome_layout_with(
        state,
        viewport_w,
        viewport_h,
        &mut LabelWidths::measuring(backend),
    )
}

fn chrome_layout_with(
    state: &EditorState,
    viewport_w: f32,
    viewport_h: f32,
    widths: &mut LabelWidths<'_>,
) -> ChromeLayout {
    if workspace_docked(state) {
        return ChromeLayout {
            file_pill: None,
            actions: None,
            panel_toggle: None,
        };
    }
    let ui = &state.editor_ui;
    let (cx0, cy0, cw, _ch) = canvas_region(state, viewport_w, viewport_h);
    let top = cy0 + CHROME_INSET_TOP;
    let actions_widget = CanvasActions::for_editor_ui(ui);
    // The window controls always sit over the canvas's top-left corner
    // (#86: no rail strip any more), so the pill starts right of them.
    let controls = window_controls_inset(ui.window_fullscreen);
    let left = cx0 + CHROME_INSET_X.max(controls + CHROME_MIN_GAP);
    let pill_widget = FilePill::for_editor(state);
    let origin = Point2D::new(left, top);
    // What gives way on a narrow canvas, in order: the action pill's spare
    // width, the page's name, the file pill.
    let mut file_pill = None;
    let mut actions = None;
    for (tight, page) in [(false, true), (true, true), (true, false)] {
        actions = (cw >= actions_widget.width(tight, widths) + CHROME_INSET_X * 2.0)
            .then(|| actions_widget.layout_right(cx0 + cw - CHROME_INSET_X, top, tight, widths));
        let pill = pill_widget.layout_at(origin, page, widths);
        let limit = actions.map_or(cx0 + cw, |a| a.rect.origin.x - CHROME_MIN_GAP);
        if pill.rect.origin.x + pill.rect.size.x <= limit {
            file_pill = Some(pill);
            break;
        }
    }
    let toggle = floating_panels::panel_toggle_rect(state);
    ChromeLayout {
        file_pill,
        actions,
        panel_toggle: (!ui.preview.mode && toggle.origin.x + toggle.size.x <= cx0 + cw)
            .then_some(toggle),
    }
}

/// What the floating chrome has under `point`, if anything — the one
/// hit-test press, hover and tooltip routing all share.
pub fn chrome_hit_at(
    state: &EditorState,
    viewport_w: f32,
    viewport_h: f32,
    point: Point2D,
) -> Option<crate::widgets::ChromeHit> {
    let chrome = chrome_layout(state, viewport_w, viewport_h);
    if chrome.panel_toggle.is_some_and(|rect| rect.contains(point)) {
        return Some(crate::widgets::ChromeHit::TogglePanel);
    }
    let ui = &state.editor_ui;
    chrome
        .file_pill
        .and_then(|layout| FilePill::for_editor(state).hit_test(&layout, point))
        .or_else(|| {
            chrome
                .actions
                .and_then(|layout| CanvasActions::for_editor_ui(ui).hit_test(&layout, point))
        })
}

/// Whether `point` lands on the floating chrome's surface at all (a press
/// in a pill's padding is still the pill's, never the canvas's).
pub fn over_chrome(state: &EditorState, viewport_w: f32, viewport_h: f32, point: Point2D) -> bool {
    let chrome = chrome_layout(state, viewport_w, viewport_h);
    chrome.file_pill.is_some_and(|p| p.rect.contains(point))
        || chrome.actions.is_some_and(|a| a.rect.contains(point))
        || chrome.panel_toggle.is_some_and(|t| t.contains(point))
}

/// Whether `point` lands on floating chrome that sits over the canvas but
/// is not a card: the file pill, the action group, the panel toggle, the
/// tool rail (when it paints) and the zoom pill. [`over_canvas`] already
/// excludes the cards; the chat panel is host geometry, so hosts add it.
/// Canvas-only readers that must not see the pointer through the chrome
/// (the shader `mouse` uniform) combine the three.
pub fn over_floating_chrome(
    state: &EditorState,
    viewport_w: f32,
    viewport_h: f32,
    point: Point2D,
) -> bool {
    if over_chrome(state, viewport_w, viewport_h, point) {
        return true;
    }
    // The hosts' toolbar paint guard (native `paint.rs`).
    let (_, _, canvas_w, _) = canvas_region(state, viewport_w, viewport_h);
    let toolbar_painted = toolbar_fits(canvas_w)
        && !state.editor_ui.workspace.visible
        && !state.editor_ui.preview.mode;
    if toolbar_painted && toolbar_rect_for(state, viewport_w, viewport_h).contains(point) {
        return true;
    }
    status_bar_rect(state, viewport_w, viewport_h).is_some_and(|rect| rect.contains(point))
}

/// Whether a press at `point` belongs to the window rather than the app:
/// the canvas's top band where no floating chrome sits. Desktop only — the web host has no window. The
/// caller still has to rule out a canvas node under the point (that
/// needs the scene) before it drags.
pub fn window_drag_band_at(
    state: &EditorState,
    viewport_w: f32,
    viewport_h: f32,
    point: Point2D,
) -> bool {
    if !WINDOW_CONTROLS_AVAILABLE || workspace_docked(state) {
        return false;
    }
    if point.y < 0.0 || point.y >= WINDOW_STRIP_H {
        return false;
    }
    let (cx0, _cy0, cw, _ch) = canvas_region(state, viewport_w, viewport_h);
    if point.x < cx0 || point.x >= cx0 + cw {
        return false;
    }
    !over_chrome(state, viewport_w, viewport_h, point)
        && !toolbar_rect_for(state, viewport_w, viewport_h).contains(point)
}

/// The floating tool rail (#86): at the window's left edge, beside the left
/// card when it is open (it slides with the card). Inside the workspace
/// it keeps its old place, inset from the dock's canvas edge and centred
/// on its height. `toolbar_h` comes from the widget's own layout pass,
/// which is why it is a parameter rather than derived.
pub fn toolbar_rect(state: &EditorState, viewport_w: f32, viewport_h: f32, toolbar_h: f32) -> Rect {
    let (canvas_left, canvas_top, _canvas_w, canvas_h) =
        canvas_region(state, viewport_w, viewport_h);
    let toolbar_w = state.editor_ui.chrome_density.metrics().tool_rail_width();
    if !workspace_docked(state) {
        // In a short window its buttons get lower, down to where the cards
        // end, so the last one stays in reach.
        let top = canvas_top + floating_panels::CARD_TOP;
        let room = viewport_h - floating_panels::CARD_INSET - top;
        return Rect::xywh(
            floating_panels::tool_column_x(state),
            top,
            toolbar_w,
            toolbar_h.min(room.max(0.0)),
        );
    }
    let centred = canvas_top + (canvas_h - toolbar_h) / 2.0;
    Rect {
        origin: Point2D::new(
            canvas_left + TOOLBAR_INSET_X,
            centred.max(canvas_top + TOOLBAR_INSET_Y),
        ),
        size: Point2D::new(toolbar_w, toolbar_h),
    }
}

/// Whether the canvas is wide enough to float the toolbar without it
/// covering the whole band. Below this the hosts skip painting it.
pub fn toolbar_fits(canvas_w: f32) -> bool {
    canvas_w > ChromeMetrics::COMFORTABLE.tool_rail_width() + TOOLBAR_INSET_X * 2.0
}

/// Intrinsic height of the floating tool column — the widget's own
/// layout pass, which depends on how many tool slots are live. Both
/// hosts used to re-spell this `LayoutCx` dance at every hit-test site.
pub fn toolbar_layout_height(state: &EditorState) -> f32 {
    crate::widgets::Toolbar::for_editor(state).size().y
}

/// [`toolbar_rect`] measured against the live [`toolbar_layout_height`]
/// — the form every hit-test / hover site wants (paint already has the
/// height in hand from its own layout pass).
pub fn toolbar_rect_for(state: &EditorState, viewport_w: f32, viewport_h: f32) -> Rect {
    toolbar_rect(state, viewport_w, viewport_h, toolbar_layout_height(state))
}

/// Bottom-right floating StatusBar pill. `None` when the canvas is too
/// narrow to float it — the hosts' paint guard and their event-time
/// hit-test must agree, so both read this one answer.
pub fn status_bar_rect(state: &EditorState, viewport_w: f32, viewport_h: f32) -> Option<Rect> {
    let (canvas_left, canvas_top, canvas_w, canvas_h) =
        canvas_region(state, viewport_w, viewport_h);
    if canvas_w <= STATUS_BAR_WIDTH + STATUS_INSET * 2.0 {
        return None;
    }
    let canvas_right = canvas_left + canvas_w;
    Some(Rect {
        origin: Point2D::new(
            canvas_right - STATUS_BAR_WIDTH - STATUS_INSET,
            canvas_top + canvas_h - STATUS_BAR_HEIGHT - STATUS_INSET,
        ),
        size: Point2D::new(STATUS_BAR_WIDTH, STATUS_BAR_HEIGHT),
    })
}

/// Screen-space rect of a live marquee drag, normalized so either drag
/// direction yields a positive-size rect. `None` below 1 px on either
/// axis — a sub-pixel band would paint as a stray hairline.
pub fn marquee_rect(m: &MarqueeDragState) -> Option<Rect> {
    let w = (m.current_screen_x - m.start_screen_x).abs();
    let h = (m.current_screen_y - m.start_screen_y).abs();
    if w < 1.0 || h < 1.0 {
        return None;
    }
    Some(Rect {
        origin: Point2D::new(
            m.start_screen_x.min(m.current_screen_x),
            m.start_screen_y.min(m.current_screen_y),
        ),
        size: Point2D::new(w, h),
    })
}

/// Whether `(x, y)` is inside the canvas region (inclusive of its
/// edges, matching the paint clip) and not under a floating card: the
/// canvas runs under the cards (#86), but a press, hover or wheel on a
/// card is never the canvas's.
pub fn over_canvas(state: &EditorState, x: f32, y: f32, viewport_w: f32, viewport_h: f32) -> bool {
    let (cx0, cy0, cw, ch) = canvas_region(state, viewport_w, viewport_h);
    x >= cx0
        && x <= cx0 + cw
        && y >= cy0
        && y <= cy0 + ch
        && !floating_panels::over_floating_card(state, viewport_w, viewport_h, Point2D::new(x, y))
}

/// Screen → document point through the canvas region, WITHOUT the
/// region bound-check.
///
/// Every path that has already established it owns the gesture — a pen
/// session in flight, an anchor / handle drag, a shape-create drag, a
/// press that passed its own `over_canvas` guard — needs the document
/// point even when the cursor has wandered off the region, so it must
/// not go through [`canvas_doc_point`]'s `None`. Both hosts used to
/// re-spell the `(x - cx0, y - cy0)` offset inline at ~10 sites, which
/// is exactly the drift the coordinate invariant forbids.
pub fn canvas_doc_point_unclamped(state: &EditorState, x: f32, y: f32) -> Point2D {
    let (cx0, cy0) = canvas_origin(state);
    state.viewport.to_document(Point2D::new(x - cx0, y - cy0))
}

/// Screen → document point through the canvas region. `None` when the
/// point is outside the region.
pub fn canvas_doc_point(
    state: &EditorState,
    x: f32,
    y: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> Option<Point2D> {
    over_canvas(state, x, y, viewport_w, viewport_h)
        .then(|| canvas_doc_point_unclamped(state, x, y))
}

/// Document point at the centre of the canvas region — where "insert
/// this here" actions (Component-Browser insert, clipboard paste,
/// dropped file) place their content.
pub fn canvas_centre_doc_point(state: &EditorState, viewport_w: f32, viewport_h: f32) -> Point2D {
    let (_cx0, _cy0, cw, ch) = canvas_region(state, viewport_w, viewport_h);
    state.viewport.to_document(Point2D::new(cw / 2.0, ch / 2.0))
}

/// 8 screen-px grab radius (TS `PATH_CONTROL_HIT_RADIUS`), squared and
/// expressed in doc space so the comparison stays multiplication-only.
fn grab_radius_sq(zoom: f32) -> f32 {
    64.0 / (zoom * zoom)
}

/// Hit-test the selected Path node's anchors / bezier handles at screen
/// point `(x, y)`. Returns `(node id, anchor index, what was grabbed)`.
///
/// Handles hit-test before anchors — TS `hitTestPathControl` walks
/// handleOut → handleIn across all anchors first
/// (`skia-hit-handlers.ts:136-159`). Ghost (unset) handles are grabbable
/// only with the Pen tool; the Select-tool editor shows existing handles
/// only (TS overlay parity).
pub fn path_anchor_hit(
    state: &EditorState,
    scene: &LayoutScene,
    x: f32,
    y: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> Option<(String, usize, AnchorDragTarget)> {
    use crate::layout_scene::NodeKind;
    use crate::widgets::path_handle_positions;
    use de_editor_core::pen::PathHandleSide;

    if !matches!(
        state.tool,
        de_editor_core::Tool::Pen | de_editor_core::Tool::Select
    ) {
        return None;
    }
    if state.selection_count() != 1 {
        return None;
    }
    let sel = state.selection.anchor.as_str().to_string();
    let node = scene.active_page()?.find(&sel)?;
    if !matches!(node.kind, NodeKind::Path) {
        return None;
    }
    let (cx0, cy0, _cw, _ch) = canvas_region(state, viewport_w, viewport_h);
    let zoom = state.viewport.zoom.max(0.0001);
    let canvas_local = Point2D::new(x - cx0, y - cy0);
    let mut doc = state.viewport.to_document(canvas_local);
    // Un-rotate the cursor into the node's local frame — handle
    // positions are stored unrotated but the path paints rotated.
    if node.rotation.abs() > f32::EPSILON {
        let b: Rect = node.aggregate_bounds();
        let centre = Point2D::new(b.origin.x + b.size.x / 2.0, b.origin.y + b.size.y / 2.0);
        doc = crate::widgets::rotate_point(doc, centre, -node.rotation);
    }
    let r2 = grab_radius_sq(zoom);
    let hit = |p: Point2D| (doc.x - p.x).powi(2) + (doc.y - p.y).powi(2) <= r2;
    let pen_tool = matches!(state.tool, de_editor_core::Tool::Pen);
    for (i, a) in node.path_anchors.iter().enumerate() {
        let (hin, hout) = path_handle_positions(a, zoom);
        if (a.handle_out.is_some() || pen_tool) && hit(hout) {
            return Some((
                sel.clone(),
                i,
                AnchorDragTarget::Handle(PathHandleSide::Out),
            ));
        }
        if (a.handle_in.is_some() || pen_tool) && hit(hin) {
            return Some((sel.clone(), i, AnchorDragTarget::Handle(PathHandleSide::In)));
        }
    }
    for (i, a) in node.path_anchors.iter().enumerate() {
        if hit(a.pos) {
            return Some((sel.clone(), i, AnchorDragTarget::Anchor));
        }
    }
    // Paths without resolved anchor data fall back to `points`.
    if node.path_anchors.is_empty() {
        for (i, p) in node.points.iter().enumerate() {
            if hit(*p) {
                return Some((sel.clone(), i, AnchorDragTarget::Anchor));
            }
        }
    }
    None
}
