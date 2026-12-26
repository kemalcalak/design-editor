//! The properties card as drawn (#402): no taller than the panel's content,
//! so everything below a short one is the canvas's.
//!
//! The pointer asks for it several times per move, and resolving the panel
//! walks the document. What was painted is remembered with what it was
//! painted for; only a pointer that comes between an edit and its paint, or
//! while a menu hangs from the panel, resolves the panel again.

use std::cell::RefCell;

use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::{EditorState, NodeId, PropertyTab};

use crate::theme::Theme;
use crate::widgets::floating_panels::{paint_card, right_card_on_screen, right_card_rect};
use crate::widgets::{PaintCx, PropertyPanel};
use crate::{Point2D, Rect, RenderBackend};

/// What a painted card was painted for.
#[derive(Debug, Clone, PartialEq)]
struct Subject {
    slot: Rect,
    revision: u64,
    anchor: NodeId,
    selected: usize,
    density: ChromeDensity,
    tab: PropertyTab,
}

impl Subject {
    fn of(state: &EditorState, slot: Rect) -> Self {
        Self {
            slot,
            revision: state.document_revision(),
            anchor: state.selection.anchor.clone(),
            selected: state.selection_count(),
            density: state.editor_ui.chrome_density,
            tab: state.editor_ui.property_tab,
        }
    }
}

thread_local! {
    static PAINTED: RefCell<Option<(Subject, Rect)>> = const { RefCell::new(None) };
}

/// Paint the panel in its slot: the card with the sections, then the menus
/// over it.
pub fn paint(
    backend: &mut dyn RenderBackend,
    theme: &Theme,
    state: &EditorState,
    panel: &PropertyPanel,
    slot: Rect,
) {
    let card = panel.card_rect(slot);
    PAINTED.set(Some((Subject::of(state, slot), card)));
    paint_card(backend, theme, card, |backend| {
        panel.paint_body(&mut PaintCx { backend }, slot);
    });
    panel.paint_menus(&mut PaintCx { backend }, slot);
}

/// The card's rect. Callers gate on the panel resolving for the selection.
pub fn right_card_surface(state: &EditorState, viewport_w: f32, viewport_h: f32) -> Rect {
    let slot = right_card_rect(state, viewport_w, viewport_h);
    let subject = Subject::of(state, slot);
    let painted = PAINTED.with_borrow(|painted| {
        painted
            .as_ref()
            .filter(|(of, _)| *of == subject)
            .map(|(_, card)| *card)
    });
    painted.unwrap_or_else(|| {
        PropertyPanel::for_selection(state).map_or(slot, |panel| panel.card_rect(slot))
    })
}

/// Whether the properties panel, open menus included, is under `point`.
pub fn over_right_card(
    state: &EditorState,
    viewport_w: f32,
    viewport_h: f32,
    point: Point2D,
) -> bool {
    let slot = right_card_rect(state, viewport_w, viewport_h);
    // The rect first: the visibility test walks the selection.
    if !slot.contains(point) || !right_card_on_screen(state) {
        return false;
    }
    right_card_surface(state, viewport_w, viewport_h).contains(point)
        || (state.editor_ui.property_menu_open()
            && PropertyPanel::for_selection(state).is_some_and(|panel| panel.covers(slot, point)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::label_fit_test_support::fresh_backend;

    const W: f32 = 1200.0;
    const H: f32 = 1600.0;

    fn state() -> EditorState {
        let doc = jian_ops_schema::load_str(
            r##"{"version":"1.0.0","children":[
              {"type":"rectangle","id":"a","x":0,"y":0,"width":80,"height":30},
              {"type":"text","id":"b","x":0,"y":90,"content":"Hello"}]}"##,
        )
        .expect("fixture")
        .value;
        let mut state = EditorState::from_document(doc);
        state
            .editor_ui
            .set_chrome_density(ChromeDensity::Comfortable);
        state.set_single_selection(NodeId::new("a"));
        state
    }

    fn painted_card(state: &EditorState) -> Rect {
        let panel = PropertyPanel::for_selection(state).expect("panel");
        let slot = right_card_rect(state, W, H);
        let theme = crate::widgets::editor_state_ext::theme_for(&state.editor_ui);
        paint(&mut fresh_backend(), &theme, state, &panel, slot);
        panel.card_rect(slot)
    }

    /// The remembered card answers for what it was painted for, never for
    /// another selection, density, tab or document.
    #[test]
    fn a_remembered_card_is_only_used_for_its_own_panel() {
        let mut state = state();
        let shape = painted_card(&state);
        assert!(shape.size.y < right_card_rect(&state, W, H).size.y);
        assert_eq!(right_card_surface(&state, W, H), shape);

        state.set_single_selection(NodeId::new("b"));
        let text = right_card_surface(&state, W, H);
        assert_ne!(text, shape);
        assert_eq!(text, painted_card(&state));

        state.editor_ui.set_chrome_density(ChromeDensity::Compact);
        let compact = right_card_surface(&state, W, H);
        assert!(compact.size.y < text.size.y);

        state.editor_ui.property_tab = PropertyTab::Code;
        assert_eq!(
            right_card_surface(&state, W, H),
            right_card_rect(&state, W, H)
        );
    }
}
