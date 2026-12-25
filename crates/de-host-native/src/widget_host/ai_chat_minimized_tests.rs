//! The retired minimized AI chat bar. On desktop the conversation has
//! ONE home — the rail's Agent tab — and everywhere else the chat is
//! the composer card docked at the canvas floor, so `chat.minimize()`
//! no longer has a form to take. These tests pin that retirement, and
//! the floor-docked card that took the bar's place.

use super::WidgetHostNative;
use de_editor_core::LeftPanelTab;
use de_editor_ui::widgets::host_canvas_geometry::{AICHAT_INSET_BOTTOM, AICHAT_INSET_LEFT};
use de_editor_ui::widgets::{AIChatHit, AIChatPlaceholder, AI_CHAT_MINIMIZED_HEIGHT};
use de_editor_ui::Point2D;

const VIEWPORT: (f32, f32) = (1200.0, 800.0);

/// The card's width at this viewport, derived the way
/// `pinned_chat` derives it — not a second copy of the constant.
fn composer_card_width(host: &WidgetHostNative) -> f32 {
    // The pill keeps its density's width wherever the window has room for it.
    host.editor_state()
        .editor_ui
        .chrome_density
        .metrics()
        .composer_width
}

/// RETIRED BEHAVIOUR (minimizing to a bar): the chat used to collapse
/// into a `AI_CHAT_MINIMIZED_HEIGHT` strip docked at the canvas floor.
/// On the Agent tab `chat.minimize()` is now inert state — the pinned
/// rect neither shrinks to a bar nor moves to the floor. If a floating
/// panel ever comes back and honors this flag again, the rect equality
/// below breaks.
#[test]
fn minimizing_on_the_agent_tab_leaves_the_pinned_rect_untouched() {
    let mut host = WidgetHostNative::new();
    // The expanded chat panel lives in the rail's Agent tab; anywhere
    // else the chat is composer-only, so put the rail on its home.
    host.editor_state_mut().editor_ui.enter_chat_tab();
    let before = host
        .ai_chat_rect(VIEWPORT.0, VIEWPORT.1)
        .expect("pinned panel placed");

    host.editor_state_mut().chat.minimize();
    assert!(host.editor_state().chat.is_minimized(), "state flag set");

    let after = host
        .ai_chat_rect(VIEWPORT.0, VIEWPORT.1)
        .expect("still pinned, minimized is not a form");
    assert_eq!(after, before);
    assert!(
        after.size.y > AI_CHAT_MINIMIZED_HEIGHT,
        "the pinned panel must not shrink to the old bar height"
    );
    let (_cx0, cy0, _cw, ch) = host.canvas_region(VIEWPORT.0, VIEWPORT.1);
    assert_ne!(
        after.origin.y,
        cy0 + ch - AI_CHAT_MINIMIZED_HEIGHT - AICHAT_INSET_BOTTOM,
        "the minimized bar's old floor dock must not come back"
    );
}

/// The composer card is what appears everywhere the rail is NOT on the
/// Agent tab: a pill docked at the canvas floor (#86: centred, and clear
/// of the open left card and the zoom pill).
#[test]
fn the_composer_card_docks_at_the_canvas_floor_when_the_rail_is_on_layers() {
    let host = WidgetHostNative::new();
    assert_eq!(
        host.editor_state().editor_ui.slides_panel.tab,
        LeftPanelTab::Layers,
        "fixture starts on the default Layers tab"
    );
    assert!(host.editor_state().editor_ui.chat_composer_only());

    let (cx0, cy0, _cw, ch) = host.canvas_region(VIEWPORT.0, VIEWPORT.1);
    let width = composer_card_width(&host);
    let height = AIChatPlaceholder::from_editor(host.editor_state()).composer_only_height(width);
    let card = host
        .ai_chat_rect(VIEWPORT.0, VIEWPORT.1)
        .expect("composer card placed");

    let _ = cx0;
    let left_card = de_editor_ui::widgets::host_canvas_geometry::layer_panel_rect(
        host.editor_state(),
        VIEWPORT.1,
    );
    assert!(card.origin.x >= left_card.origin.x + left_card.size.x + AICHAT_INSET_LEFT);
    let status = host
        .status_bar_rect(VIEWPORT.0, VIEWPORT.1)
        .expect("zoom pill");
    assert!(card.origin.x + card.size.x <= status.origin.x);
    assert_eq!(card.origin.y + card.size.y, cy0 + ch - AICHAT_INSET_BOTTOM);
    assert_eq!(card.size.x, width);
    assert_eq!(card.size.y, height);

    // Contrast: with the rail on the chat's home there is no card —
    // the same getter resolves the tall pinned column instead.
    let mut pinned_host = WidgetHostNative::new();
    pinned_host.editor_state_mut().editor_ui.enter_chat_tab();
    let pinned = pinned_host
        .ai_chat_rect(VIEWPORT.0, VIEWPORT.1)
        .expect("pinned panel placed");
    assert!(pinned.size.y > card.size.y);
    assert_ne!(pinned.origin, card.origin);
}

/// RETIRED BEHAVIOUR (the dragged bar): the bar honoured the horizontal
/// half of a position left over from dragging the floating panel. The
/// composer card honours NEITHER half — it is a dock, not a window, so
/// a stale drag position cannot lift it off the canvas floor.
#[test]
fn a_stale_drag_position_cannot_move_the_composer_card_off_the_canvas_floor() {
    let mut host = WidgetHostNative::new();
    {
        let state = host.editor_state_mut();
        state.chat.panel_position = Some((600.0, 100.0));
        state.chat.anchor = de_editor_core::ChatAnchor::TopRight;
    }
    let (cx0, cy0, _cw, ch) = host.canvas_region(VIEWPORT.0, VIEWPORT.1);
    let card = host
        .ai_chat_rect(VIEWPORT.0, VIEWPORT.1)
        .expect("card placed");

    let _ = cx0;
    let fresh = WidgetHostNative::new()
        .ai_chat_rect(VIEWPORT.0, VIEWPORT.1)
        .expect("card placed");
    assert_eq!(card.origin, fresh.origin, "the stale drag is ignored");
    assert_eq!(card.origin.y + card.size.y, cy0 + ch - AICHAT_INSET_BOTTOM);
}

/// RETIRED BEHAVIOUR (expand-on-click): clicking the minimized bar used
/// to expand the panel and hand over the caret, because the bar read as
/// an input. The caret half of that promise lives on in the card: a
/// click in the composer's text box focuses it — without taking the
/// rail anywhere (only a send or a header glyph opens the Agent tab).
#[test]
fn clicking_the_composer_cards_input_hands_over_the_caret() {
    let mut host = WidgetHostNative::new();
    let card = host
        .ai_chat_rect(VIEWPORT.0, VIEWPORT.1)
        .expect("card placed");
    let text = AIChatPlaceholder::from_editor(host.editor_state()).input_text_rect(card);
    let point = Point2D::new(
        text.origin.x + text.size.x / 2.0,
        text.origin.y + text.size.y / 2.0,
    );

    assert!(host.apply_click(point.x, point.y, VIEWPORT.0, VIEWPORT.1));

    assert!(
        host.editor_state().chat.focused,
        "the card reads as an input, so a click hands over the caret"
    );
    assert_eq!(
        host.editor_state().editor_ui.slides_panel.tab,
        LeftPanelTab::Layers,
        "focusing the composer must not enter the chat tab"
    );
    // Focused, the pill widens and a bar above it leads to the chat; the
    // pill itself keeps its height (#402).
    let focused = host
        .ai_chat_rect(VIEWPORT.0, VIEWPORT.1)
        .expect("focused card placed");
    let sizes = host.editor_state().editor_ui.chrome_density.metrics();
    assert_eq!(card.size.y, sizes.composer_bar_height);
    assert_eq!(focused.size.x, sizes.composer_focus_width);
    assert_eq!(
        focused.size.y,
        sizes.composer_bar_height + sizes.composer_tabs_height + 6.0
    );
    let panel = AIChatPlaceholder::from_editor(host.editor_state());
    let bar_y = focused.origin.y + sizes.composer_tabs_height / 2.0;
    let opens_chat = (0..focused.size.x as usize).any(|dx| {
        let point = Point2D::new(focused.origin.x + dx as f32, bar_y);
        panel.hit_test(focused, point) == Some(AIChatHit::ToggleMaximize)
    });
    assert!(opens_chat, "the bar offers Open chat");
    // Beside the bar there is only canvas.
    assert!(!host.chat_panel_contains(focused.origin.x + 4.0, bar_y));
}

/// RETIRED BEHAVIOUR (the vacated footprint): the minimized form had to
/// give the expanded panel's footprint back to the canvas. The card
/// never had a bigger footprint, but the guarantee it stood for is
/// pinned here for its successor: everything above the card belongs to
/// the canvas, and pressing there must not open or focus the chat.
#[test]
fn a_press_above_the_composer_card_reaches_the_canvas() {
    let mut host = WidgetHostNative::new();
    let card = host
        .ai_chat_rect(VIEWPORT.0, VIEWPORT.1)
        .expect("card placed");
    let above_y = card.origin.y - 120.0;

    assert!(host.apply_press(card.origin.x + 40.0, above_y, VIEWPORT.0, VIEWPORT.1));

    assert_eq!(
        host.editor_state().editor_ui.slides_panel.tab,
        LeftPanelTab::Layers,
        "a canvas press must not enter the chat tab"
    );
    assert!(
        !host.editor_state().chat.focused,
        "a canvas press must not focus the composer"
    );
}

/// Minimizing changes the pinned panel's HEIGHT in no way at all, so
/// the width cannot drift either. (Guards the same invariant the two
/// `minimizing_keeps…` tests below do, from the geometry side.)
#[test]
fn minimizing_keeps_the_panel_x_and_width_to_the_pixel() {
    for anchor in [
        de_editor_core::ChatAnchor::BottomLeft,
        de_editor_core::ChatAnchor::BottomRight,
        de_editor_core::ChatAnchor::TopRight,
    ] {
        for width in [360.0_f32, 520.0, 288.0] {
            let mut host = WidgetHostNative::new();
            // The expanded chat panel lives in the rail's Agent tab; anywhere
            // else the chat is composer-only, so put the rail on its home.
            host.editor_state_mut().editor_ui.enter_chat_tab();
            {
                let state = host.editor_state_mut();
                state.chat.anchor = anchor;
                state.chat.panel_width = width;
            }

            let (expanded, minimized) = expanded_then_minimized(&mut host);

            assert_eq!(
                minimized.size.x, expanded.size.x,
                "{anchor:?} @ {width}: the pinned panel must stay exactly as wide"
            );
            assert_eq!(
                minimized.origin.x, expanded.origin.x,
                "{anchor:?} @ {width}: the pinned panel's left edge must not move"
            );
        }
    }
}

/// The same guarantee after a drag: the pinned panel ignores a stored
/// floating position entirely, so neither edge can jump sideways.
#[test]
fn minimizing_a_dragged_panel_keeps_its_x_and_width() {
    let mut host = WidgetHostNative::new();
    // The expanded chat panel lives in the rail's Agent tab; anywhere
    // else the chat is composer-only, so put the rail on its home.
    host.editor_state_mut().editor_ui.enter_chat_tab();
    {
        let state = host.editor_state_mut();
        state.chat.panel_position = Some((600.0, 100.0));
        state.chat.anchor = de_editor_core::ChatAnchor::TopRight;
    }

    let (expanded, minimized) = expanded_then_minimized(&mut host);

    assert_eq!(minimized.origin.x, expanded.origin.x);
    assert_eq!(minimized.size.x, expanded.size.x);
}

/// The expanded rect, then the same host's minimized rect.
fn expanded_then_minimized(
    host: &mut WidgetHostNative,
) -> (de_editor_ui::Rect, de_editor_ui::Rect) {
    let expanded = host
        .ai_chat_rect(VIEWPORT.0, VIEWPORT.1)
        .expect("panel placed");
    host.editor_state_mut().chat.minimize();
    let minimized = host
        .ai_chat_rect(VIEWPORT.0, VIEWPORT.1)
        .expect("bar placed");
    (expanded, minimized)
}
