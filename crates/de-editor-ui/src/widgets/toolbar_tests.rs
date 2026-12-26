use super::*;
use de_editor_core::chrome_metrics::ChromeDensity;

fn rail(toolbar: &Toolbar) -> Rect {
    Rect {
        origin: Point2D::new(12.0, 56.0),
        size: toolbar.size(),
    }
}

/// What a press on each place of the rail does, top to bottom.
fn presses(toolbar: &Toolbar) -> Vec<Option<ToolbarHit>> {
    let rect = rail(toolbar);
    toolbar
        .item_rects(rect)
        .filter(|(item, _)| **item != ToolbarItem::Divider)
        .map(|(_, r)| {
            let centre = Point2D::new(r.origin.x + r.size.x / 2.0, r.origin.y + r.size.y / 2.0);
            toolbar.hit_test(rect, centre)
        })
        .collect()
}

fn state(density: ChromeDensity) -> EditorState {
    let mut state = EditorState::new();
    state.editor_ui.set_chrome_density(density);
    state.editor_ui.sidebar_open = false;
    state
}

#[test]
fn the_rail_carries_the_design_buttons_in_order() {
    for density in ChromeDensity::ALL {
        let toolbar = Toolbar::for_editor(&state(density));
        assert_eq!(
            presses(&toolbar),
            [
                None, // the panel toggle, a chrome button
                Some(ToolbarHit::Tool(Tool::Select)),
                Some(ToolbarHit::Tool(Tool::Frame)),
                Some(ToolbarHit::Tool(Tool::Rect)),
                Some(ToolbarHit::Tool(Tool::Pen)),
                Some(ToolbarHit::Tool(Tool::Text)),
                Some(ToolbarHit::Action(ToolbarAction::ImportImage)),
                Some(ToolbarHit::Tool(Tool::Note)),
                Some(ToolbarHit::Tool(Tool::Hand)),
                Some(ToolbarHit::Action(ToolbarAction::OpenCommandPalette)),
            ]
        );
    }
}

#[test]
fn the_rail_has_the_approved_sizes() {
    let compact = Toolbar::for_editor(&state(ChromeDensity::Compact)).size();
    // Ten 28 px buttons and two hairline bands, 2 px apart.
    assert_eq!(compact, Point2D::new(36.0, 8.0 + 280.0 + 6.0 + 22.0));
    let comfortable = Toolbar::for_editor(&state(ChromeDensity::Comfortable)).size();
    assert_eq!(comfortable, Point2D::new(42.0, 10.0 + 320.0 + 6.0 + 22.0));
}

#[test]
fn an_open_panel_takes_its_toggle_off_the_rail() {
    let mut state = state(ChromeDensity::Compact);
    let shut = Toolbar::for_editor(&state).size().y;
    state.editor_ui.sidebar_open = true;
    let toolbar = Toolbar::for_editor(&state);
    assert_eq!(shut - toolbar.size().y, 28.0 + 3.0 + 4.0);
    let rect = rail(&toolbar);
    let top = Point2D::new(rect.origin.x + 18.0, rect.origin.y + 10.0);
    assert_eq!(
        toolbar.hit_test(rect, top),
        Some(ToolbarHit::Tool(Tool::Select))
    );
}

#[test]
fn a_slot_carries_its_last_tool_and_opens_its_menu_once_on() {
    let mut state = state(ChromeDensity::Compact);
    for (tool, slot) in [
        (Tool::Ellipse, ToolSlot::Shapes),
        (Tool::Star, ToolSlot::Shapes),
        (Tool::Browser, ToolSlot::Shapes),
        (Tool::Pencil, ToolSlot::Draw),
    ] {
        state.editor_ui.tool_slots.carry(tool);
        state.tool = Tool::Select;
        let toolbar = Toolbar::for_editor(&state);
        let rect = rail(&toolbar);
        let r = toolbar.slot_rect(rect, slot).expect("slot");
        let at = Point2D::new(r.origin.x + 5.0, r.origin.y + 5.0);
        assert_eq!(toolbar.hit_test(rect, at), Some(ToolbarHit::Tool(tool)));
        assert_eq!(
            toolbar.secondary_hit_test(rect, at),
            Some(ToolbarHit::ToggleMenu(slot))
        );
        state.tool = tool;
        let toolbar = Toolbar::for_editor(&state);
        assert!(toolbar.item_active(&ToolbarItem::Slot(slot)));
        assert_eq!(
            toolbar.hit_test(rect, at),
            Some(ToolbarHit::ToggleMenu(slot))
        );
    }
    // Neither tool pushed the other slot's out.
    assert_eq!(state.editor_ui.tool_slots.shape, Tool::Browser);
}

#[test]
fn only_slots_answer_a_right_press() {
    let toolbar = Toolbar::for_editor(&state(ChromeDensity::Compact));
    let rect = rail(&toolbar);
    let at = Point2D::new(rect.origin.x + 18.0, rect.origin.y + rect.size.y - 18.0);
    assert_eq!(toolbar.secondary_hit_test(rect, at), None);
}

#[test]
fn hit_test_outside_returns_none() {
    let toolbar = Toolbar::default_set();
    let rect = rail(&toolbar);
    assert_eq!(toolbar.hit_test(rect, Point2D::new(-10.0, -10.0)), None);
    assert_eq!(toolbar.hit_test(rect, Point2D::new(1000.0, 1000.0)), None);
}

#[test]
fn for_editor_picks_up_active_tool_and_pressed_button() {
    let mut state = EditorState::new();
    state.tool = Tool::Frame;
    state.editor_ui.pressed_button = Some(de_editor_core::ButtonPressTarget::Toolbar(
        de_editor_core::ToolbarHover::Tool(Tool::Hand),
    ));
    let toolbar = Toolbar::for_editor(&state);
    assert_eq!(toolbar.active, Tool::Frame);
    assert_eq!(
        toolbar.pressed,
        Some(de_editor_core::ToolbarHover::Tool(Tool::Hand))
    );
}

#[test]
fn no_widget_tools_on_the_rail() {
    let toolbar = Toolbar::default_set();
    assert!(!toolbar
        .items
        .iter()
        .any(|i| matches!(i, ToolbarItem::Tool(t, _) if t.is_widget())));
}

#[test]
fn access_node_advertises_toolbar_role() {
    let node = Toolbar::default_set().access_node();
    assert_eq!(node.role(), accesskit::Role::Toolbar);
    assert_eq!(node.label(), Some("Toolbar"));
}

/// The smallest window is shorter than the Comfortable rail: every button
/// stays inside it, apart from its neighbours and in reach of a press.
#[test]
fn the_rail_fits_the_smallest_window() {
    use crate::widgets::host_canvas_geometry::{pinned_chat, toolbar_rect_for, PinnedChat};
    for density in ChromeDensity::ALL {
        for sidebar in [false, true] {
            let mut state = state(density);
            state.editor_ui.sidebar_open = sidebar;
            let toolbar = Toolbar::for_editor(&state);
            let rail = toolbar_rect_for(&state, 640.0, 400.0);
            assert!(rail.origin.y + rail.size.y <= 400.0, "{density:?}");
            let mut bottom = rail.origin.y;
            for (item, at) in toolbar.item_rects(rail) {
                assert!(at.origin.y >= bottom, "{density:?} {item:?}");
                bottom = at.origin.y + at.size.y;
                assert!(at.size.y >= 24.0 || *item == ToolbarItem::Divider);
            }
            assert!(bottom <= rail.origin.y + rail.size.y, "{density:?}");
            let last = Point2D::new(rail.origin.x + rail.size.x / 2.0, bottom - 2.0);
            let palette = ToolbarHit::Action(ToolbarAction::OpenCommandPalette);
            assert_eq!(toolbar.hit_test(rail, last), Some(palette));
            // A window with room keeps the density's own button.
            let tall = toolbar_rect_for(&state, 1200.0, 800.0);
            assert_eq!(tall.size, toolbar.size());
            // The composer never lies over the rail's last button.
            for (w, h) in [(640.0, 400.0), (900.0, 520.0), (1200.0, 800.0)] {
                for focused in [false, true] {
                    state.chat.focused = focused;
                    let rail = toolbar_rect_for(&state, w, h);
                    let Some(PinnedChat::Composer { x, bottom, .. }) = pinned_chat(&state, w, h)
                    else {
                        assert!(sidebar, "{w}x{h}");
                        continue;
                    };
                    let beside = x >= rail.origin.x + rail.size.x;
                    let below = rail.origin.y + rail.size.y <= bottom - 90.0;
                    assert!(beside || below, "{density:?} {w}x{h} {focused}");
                }
            }
        }
    }
}
