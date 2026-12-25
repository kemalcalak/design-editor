//! The properties card is as tall as its content (#402): what is below it is
//! the canvas, for presses, hover, the wheel and the cursor, and a menu that
//! reaches past it is still the panel's.

use super::inspector_tests::{both, click, panel, press, H, W};
use super::WidgetHostNative;
use de_editor_core::Tool;
use de_editor_ui::widgets::floating_panels::{over_right_card, right_card_surface};
use de_editor_ui::widgets::PropertyPanelAction as A;
use de_editor_ui::{Point2D, Rect};

/// Put the page's frame under the slot's lower part and return the drawn
/// card with a point below it that is over that frame.
fn below_the_card(host: &mut WidgetHostNative) -> (Rect, Point2D) {
    let (panel, slot) = panel(host);
    let card = panel.card_rect(slot);
    let floor = slot.origin.y + slot.size.y;
    assert!(
        card.origin.y + card.size.y < floor - 100.0,
        "a short panel in a tall window: {card:?} in {slot:?}"
    );
    let point = Point2D::new(card.origin.x + 60.0, card.origin.y + card.size.y + 40.0);
    // The middle of the frame's second child.
    let view = &mut host.editor_state.viewport;
    view.zoom = 1.0;
    view.pan_x = point.x - 30.0;
    view.pan_y = point.y - 90.0;
    host.mark_paint_dirty_for_test();
    host.refresh_layout_scene();
    (card, point)
}

#[test]
fn a_press_below_a_short_card_reaches_the_canvas() {
    both("btn", |host| {
        let (card, point) = below_the_card(host);
        assert!(host.apply_cursor_move(point.x, point.y));
        let hover = host.editor_state.editor_ui.canvas_hover_node.clone();
        assert_eq!(hover.expect("hovers the shape").as_str(), "tall");

        click(host, point);
        assert_eq!(host.editor_state.selection.anchor.as_str(), "tall");

        // On the card the same press stays the panel's.
        let (panel, slot) = panel(host);
        let on_card = Point2D::new(card.origin.x + 4.0, card.origin.y + 60.0);
        assert!(panel.covers(slot, on_card));
        click(host, on_card);
        assert_eq!(host.editor_state.selection.anchor.as_str(), "tall");
    });
}

#[test]
fn the_wheel_pans_the_canvas_below_the_card_and_not_through_it() {
    both("row", |host| {
        let (card, point) = below_the_card(host);
        let before = host.editor_state.viewport;
        let middle = card.origin.y + card.size.y / 2.0;
        host.apply_pan_gesture(point.x, middle, 0.0, -30.0, W, H);
        assert_eq!(host.editor_state.viewport, before);
        assert!(host.apply_pan_gesture(point.x, point.y, 0.0, -30.0, W, H));
        assert_ne!(host.editor_state.viewport, before);
        assert_eq!(
            host.editor_state.editor_ui.property_panel_scroll.offset,
            0.0
        );
    });
}

#[test]
fn a_shape_can_be_drawn_below_the_card() {
    both("row", |host| {
        let (_, point) = below_the_card(host);
        // Nothing under the pointer but the canvas.
        host.editor_state.viewport.pan_x -= 3000.0;
        host.apply_set_tool(Tool::Rect);
        let over_canvas = host.cursor_hint(point.x, point.y, W, H);
        assert_eq!(over_canvas, host.cursor_hint(400.0, 900.0, W, H));
        assert!(host.apply_press(point.x, point.y, W, H));
        host.apply_cursor_move(point.x + 30.0, point.y + 20.0);
        host.apply_release_with_viewport(W, H);
        assert!(host.editor_state.history.can_undo(), "a node was added");
    });
}

#[test]
fn a_menu_past_the_card_keeps_the_pointer() {
    both("row", |host| {
        below_the_card(host);
        press(host, A::ToggleEffectAddPicker);
        let (panel, slot) = panel(host);
        let card = panel.card_rect(slot);
        let past = Point2D::new(
            slot.origin.x + slot.size.x - 40.0,
            card.origin.y + card.size.y + 6.0,
        );
        assert!(panel.covers(slot, past), "the menu hangs past the card");
        assert!(over_right_card(&host.editor_state, W, H, past));
        assert!(!host.over_canvas(past.x, past.y, W, H));
        let before = host.editor_state.viewport;
        host.apply_pan_gesture(past.x, past.y, 0.0, -30.0, W, H);
        assert_eq!(host.editor_state.viewport, before);

        // A row down there still works.
        let (row, _) = (0..40)
            .map(|i| Point2D::new(past.x, past.y + i as f32 * 4.0))
            .find_map(|p| panel.effect_add_menu_row_at(slot, p).map(|row| (p, row)))
            .expect("a row past the card");
        host.apply_cursor_move(row.x, row.y);
        assert!(host.editor_state.editor_ui.effect_add_menu_hover.is_some());
        click(host, row);
        let node = super::inspector_tests::node(host, "row");
        assert_eq!(node["effects"].as_array().map(Vec::len), Some(1));
    });
}

#[test]
fn a_long_panel_ends_at_the_old_floor_and_scrolls() {
    both("row", |host| {
        let h = 420.0;
        host.last_viewport_h = h;
        let state = &host.editor_state;
        let slot = host.property_rect(W, h);
        assert_eq!(right_card_surface(state, W, h), slot);
        assert_eq!(slot.origin.y, 56.0);
        assert_eq!(slot.origin.y + slot.size.y, h - 12.0 - 34.0 - 8.0);
        assert!(host.apply_pan_gesture(slot.origin.x + 40.0, 200.0, 0.0, -50.0, W, h));
        assert_eq!(
            host.editor_state.editor_ui.property_panel_scroll.offset,
            50.0
        );
    });
}
