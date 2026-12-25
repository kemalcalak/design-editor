//! The draft of the composer over the canvas (#402) under the pointer: the
//! press that focuses it widens the pill, so a caret placed before and a
//! pointer read after would belong to two different layouts.

use super::WidgetHostNative;
use crate::backend::{NativeBackend, NativeFrameBackend};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_ui::widgets::{AIChatHit, AIChatPlaceholder};
use de_editor_ui::{Point2D, Rect};

const WINDOW: (f32, f32) = (1600.0, 1000.0);
const SHORT: &str = "Make the button larger please";
const LONG: &str = "Make the button larger please, line the three cards up with the \
    heading, give the footer more room, and use the accent colour for every link on the page";

fn host(density: ChromeDensity, draft: &str) -> WidgetHostNative {
    let mut host = WidgetHostNative::new();
    let state = host.editor_state_mut();
    state.editor_ui.chrome_density = density;
    state.editor_ui.sidebar_open = false;
    state.chat.set_input_text(draft);
    state.chat.focused = false;
    frame(&mut host);
    host
}

/// Paint once: a pointer only ever meets a layout that was on screen.
fn frame(host: &mut WidgetHostNative) {
    let mut backend = NativeBackend::with_dpi(1.0);
    let size = (WINDOW.0 as i32, WINDOW.1 as i32);
    let mut surface = skia_safe::surfaces::raster_n32_premul(size).expect("raster surface");
    let mut frame = NativeFrameBackend::new(&mut backend, surface.canvas());
    host.paint(&mut frame, WINDOW.0, WINDOW.1);
}

fn hit(host: &WidgetHostNative, point: Point2D) -> Option<AIChatHit> {
    let rect = host.ai_chat_rect(WINDOW.0, WINDOW.1)?;
    AIChatPlaceholder::from_editor(host.editor_state()).hit_test(rect, point)
}

/// Where a press puts the caret at `offset` in the layout on screen: the
/// first such point, from the top.
fn point_at(host: &WidgetHostNative, offset: usize) -> Point2D {
    let rect = host.ai_chat_rect(WINDOW.0, WINDOW.1).expect("on screen");
    let panel = AIChatPlaceholder::from_editor(host.editor_state());
    let (w, h) = (rect.size.x as i32, rect.size.y as i32);
    (0..h / 6)
        .flat_map(|y| (0..w / 2).map(move |x| (x * 2, y * 6)))
        .map(|(x, y)| Point2D::new(rect.origin.x + x as f32, rect.origin.y + y as f32))
        .find(|point| panel.hit_test(rect, *point) == Some(AIChatHit::SelectInputText(offset)))
        .unwrap_or_else(|| panic!("offset {offset} is not on screen"))
}

fn press(host: &mut WidgetHostNative, at: Point2D) {
    assert!(host.apply_press(at.x, at.y, WINDOW.0, WINDOW.1));
}

fn caret_and_selection(host: &WidgetHostNative) -> (usize, String) {
    let input = &host.editor_state().chat.input;
    let (start, end) = input.selection().ordered();
    (input.caret(), input.text()[start..end].to_owned())
}

#[test]
fn a_press_into_a_resting_draft_only_places_the_caret() {
    for density in ChromeDensity::ALL {
        for draft in [SHORT, &wraps_only_at_rest(density), LONG] {
            let what = format!("{density:?} {draft:?}");
            let mut host = host(density, draft);
            let resting = host.ai_chat_rect(WINDOW.0, WINDOW.1).expect("on screen");
            let at = point_at(&host, 10);
            press(&mut host, at);
            assert!(host.editor_state().chat.focused, "{what}");
            let focused = host.ai_chat_rect(WINDOW.0, WINDOW.1).expect("on screen");
            assert!(focused.size.x > resting.size.x, "{what}: the pill widens");
            assert_eq!(caret_and_selection(&host), (10, String::new()), "{what}");

            // The hand never holds quite still; with and without a frame.
            for step in [1.0, 2.0, 6.0] {
                host.apply_cursor_move(at.x + step, at.y);
                assert_eq!(caret_and_selection(&host), (10, String::new()), "{what}");
                frame(&mut host);
            }
            host.apply_release_with_viewport(WINDOW.0, WINDOW.1);
            assert_eq!(caret_and_selection(&host), (10, String::new()), "{what}");
        }
    }
}

/// The box of the draft's text on screen.
fn field(host: &WidgetHostNative) -> Rect {
    let rect = host.ai_chat_rect(WINDOW.0, WINDOW.1).expect("on screen");
    AIChatPlaceholder::from_editor(host.editor_state()).input_text_rect(rect)
}

/// A draft that wraps in the resting pill and is one line in the focused one.
fn wraps_only_at_rest(density: ChromeDensity) -> String {
    let mut draft = String::from("Make it");
    for _ in 0..40 {
        draft.push_str(" big");
        let mut host = host(density, &draft);
        let resting = field(&host);
        host.editor_state_mut().chat.focused = true;
        frame(&mut host);
        let focused = field(&host);
        if resting.origin.y + resting.size.y <= focused.origin.y {
            return draft;
        }
    }
    panic!("{density:?}: no draft wraps only at rest");
}

#[test]
fn a_bar_that_slides_under_the_pointer_is_not_pressed() {
    for density in ChromeDensity::ALL {
        let draft = wraps_only_at_rest(density);
        let resting = field(&host(density, &draft));
        let mut buttons = 0;
        for row in 0..resting.size.y as i32 / 6 {
            for column in 0..resting.size.x as i32 / 40 {
                let mut host = host(density, &draft);
                let at = Point2D::new(
                    resting.origin.x + column as f32 * 40.0,
                    resting.origin.y + row as f32 * 6.0,
                );
                press(&mut host, at);
                let placed = caret_and_selection(&host);
                frame(&mut host);
                buttons += usize::from(matches!(
                    hit(&host, at),
                    Some(
                        AIChatHit::NewChat
                            | AIChatHit::ToggleMaximize
                            | AIChatHit::ToggleSessionMenu
                    )
                ));
                host.apply_cursor_move(at.x + 1.0, at.y);
                host.apply_release_with_viewport(WINDOW.0, WINDOW.1);
                let state = host.editor_state();
                let ui = &state.editor_ui;
                assert!(!ui.sidebar_open && !ui.chat_session_menu_open, "{at:?}");
                assert_eq!(state.chat.tab_count(), 1, "{at:?}: a new chat");
                assert!(state.chat.focused, "{at:?}");
                assert_eq!(caret_and_selection(&host), placed, "{at:?}");
                assert_eq!(placed.1, "", "{at:?}");
            }
        }
        assert!(buttons > 0, "{density:?}: no button slid under the pointer");
    }
}

/// The button of the bar a point is on, if any.
fn on_bar_button(host: &WidgetHostNative, at: Point2D) -> bool {
    matches!(
        hit(host, at),
        Some(AIChatHit::NewChat | AIChatHit::ToggleMaximize | AIChatHit::ToggleSessionMenu)
    )
}

/// Points of a resting two-line draft that lie on a bar button once the
/// press has focused the pill, each with a host right after that press.
fn focused_onto_the_bar(density: ChromeDensity) -> Vec<(WidgetHostNative, Point2D)> {
    let draft = wraps_only_at_rest(density);
    let resting = field(&host(density, &draft));
    let mut found = Vec::new();
    for column in 0..resting.size.x as i32 / 40 {
        let mut host = host(density, &draft);
        host.set_now_ms(5_000);
        let at = Point2D::new(
            resting.origin.x + column as f32 * 40.0,
            resting.origin.y + 6.0,
        );
        press(&mut host, at);
        frame(&mut host);
        host.apply_release_with_viewport(WINDOW.0, WINDOW.1);
        if on_bar_button(&host, at) {
            found.push((host, at));
        }
    }
    assert!(!found.is_empty(), "{density:?}: no button slid under");
    found
}

#[test]
fn a_double_click_on_a_resting_draft_presses_no_bar_button() {
    for density in ChromeDensity::ALL {
        for (mut host, at) in focused_onto_the_bar(density) {
            let placed = caret_and_selection(&host);
            // A triple click too, and a hand that moves a little.
            for (step, moved) in [(180, 0.0), (420, 2.0)] {
                host.set_now_ms(5_000 + step);
                press(&mut host, Point2D::new(at.x + moved, at.y));
                host.apply_release_with_viewport(WINDOW.0, WINDOW.1);
                let state = host.editor_state();
                let ui = &state.editor_ui;
                assert!(!ui.sidebar_open && !ui.chat_session_menu_open, "{at:?}");
                assert_eq!(state.chat.tab_count(), 1, "{at:?}: a new chat");
                assert!(state.chat.focused, "{at:?}");
                assert_eq!(caret_and_selection(&host), placed, "{at:?}");
            }
        }
    }
}

#[test]
fn a_press_on_the_bar_after_a_double_click_works() {
    for density in ChromeDensity::ALL {
        for (mut host, at) in focused_onto_the_bar(density) {
            host.set_now_ms(5_000 + 401);
            press(&mut host, at);
            let state = host.editor_state();
            let ui = &state.editor_ui;
            assert!(
                ui.sidebar_open || ui.chat_session_menu_open || state.chat.tab_count() == 2,
                "{density:?} {at:?}: the button did nothing"
            );
        }
    }
}

#[test]
fn a_drag_in_the_focused_draft_selects_what_it_passes() {
    for density in ChromeDensity::ALL {
        for draft in [SHORT, LONG] {
            let mut host = host(density, draft);
            host.editor_state_mut().chat.focused = true;
            frame(&mut host);
            let (from, to) = (point_at(&host, 9), point_at(&host, 15));
            press(&mut host, from);
            assert_eq!(caret_and_selection(&host), (9, String::new()));
            host.apply_cursor_move(to.x, to.y);
            assert_eq!(caret_and_selection(&host), (15, "button".into()));
            // And back past where it started.
            let start = point_at(&host, 5);
            host.apply_cursor_move(start.x, start.y);
            assert_eq!(caret_and_selection(&host), (5, "the ".into()));
            host.apply_release_with_viewport(WINDOW.0, WINDOW.1);
            host.apply_cursor_move(to.x, to.y);
            assert_eq!(caret_and_selection(&host).1, "the ", "the drag is over");
        }
    }
}

#[test]
fn a_press_beside_the_controls_keeps_the_caret() {
    let mut host = host(ChromeDensity::Comfortable, SHORT);
    let state = host.editor_state_mut();
    state.chat.focused = true;
    state.chat.set_input_caret(4, 0);
    frame(&mut host);
    let rect = host.ai_chat_rect(WINDOW.0, WINDOW.1).expect("on screen");
    let gaps: Vec<Point2D> = (0..rect.size.y as i32 / 2)
        .flat_map(|y| (0..rect.size.x as i32 / 2).map(move |x| (x * 2, y * 2)))
        .map(|(x, y)| Point2D::new(rect.origin.x + x as f32, rect.origin.y + y as f32))
        .filter(|point| hit(&host, *point) == Some(AIChatHit::FocusInput))
        .step_by(40)
        .collect();
    assert!(!gaps.is_empty(), "nothing between the controls");
    for at in gaps {
        press(&mut host, at);
        host.apply_release_with_viewport(WINDOW.0, WINDOW.1);
        assert!(host.editor_state().chat.focused);
        assert_eq!(caret_and_selection(&host).0, 4, "{at:?}");
    }
}

#[test]
fn arrows_walk_the_composers_own_lines() {
    let mut host = host(ChromeDensity::Compact, "abcdefgh\nijklmnop\nqrstuvwx");
    host.editor_state_mut().chat.focused = true;
    host.editor_state_mut().chat.set_input_caret(9, 0);
    (host.last_viewport_w, host.last_viewport_h) = WINDOW;
    frame(&mut host);
    assert!(host.apply_chat_input_vertical_caret(true, false));
    assert_eq!(host.editor_state().chat.input.caret(), 18);
    assert!(host.apply_chat_input_vertical_caret(false, false));
    assert!(host.apply_chat_input_vertical_caret(false, false));
    assert_eq!(host.editor_state().chat.input.caret(), 0);
    assert!(host.apply_chat_input_caret(true, false));
    assert_eq!(host.editor_state().chat.input.caret(), 1);
}

/// Whether the pill, its bar or an open menu is painted at `point`.
fn painted_at(host: &WidgetHostNative, point: Point2D) -> bool {
    let rect = host.ai_chat_rect(WINDOW.0, WINDOW.1).expect("on screen");
    let panel = AIChatPlaceholder::from_editor(host.editor_state());
    panel.surface_contains(rect, point) || panel.menu_contains(rect, point)
}

#[test]
fn the_wheel_scrolls_a_long_draft_in_a_chat_that_was_minimized() {
    let draft = "one more line of the brief\n".repeat(60);
    for by_pan in [false, true] {
        let mut host = host(ChromeDensity::Compact, &draft);
        host.editor_state_mut().chat.focused = true;
        host.editor_state_mut().chat.minimize();
        frame(&mut host);
        let rect = host.ai_chat_rect(WINDOW.0, WINDOW.1).expect("on screen");
        let field = AIChatPlaceholder::from_editor(host.editor_state()).input_text_rect(rect);
        let at = field.origin + Point2D::new(40.0, 10.0);
        let scroll = |host: &WidgetHostNative| {
            AIChatPlaceholder::from_editor(host.editor_state())
                .input_scroll_state(rect)
                .0
        };
        let before = scroll(&host);
        for delta in [60.0, -60.0] {
            if by_pan {
                host.apply_pan_gesture(at.x, at.y, 0.0, delta, WINDOW.0, WINDOW.1);
            } else {
                host.apply_wheel(at.x, at.y, delta, WINDOW.0, WINDOW.1);
            }
            if scroll(&host) != before {
                break;
            }
        }
        assert_ne!(scroll(&host), before, "pan {by_pan}");
    }
}

#[test]
fn the_wheel_over_the_pill_or_its_menu_leaves_the_canvas() {
    for menu in [false, true] {
        let mut host = host(ChromeDensity::Compact, SHORT);
        host.editor_state_mut().chat.focused = true;
        host.editor_state_mut().editor_ui.chat_plus_menu_open = menu;
        frame(&mut host);
        let before = host.editor_state().viewport;
        let mut over = 0;
        for y in (0..WINDOW.1 as i32).step_by(6) {
            for x in (0..WINDOW.0 as i32).step_by(24) {
                let point = Point2D::new(x as f32, y as f32);
                // An open menu answers presses all over the window, to
                // close; only what is painted keeps the wheel.
                if !painted_at(&host, point) {
                    continue;
                }
                over += 1;
                assert!(host.apply_wheel(point.x, point.y, 40.0, WINDOW.0, WINDOW.1));
                assert!(host.apply_pan_gesture(point.x, point.y, 8.0, 8.0, WINDOW.0, WINDOW.1));
                assert_eq!(
                    host.editor_state().viewport,
                    before,
                    "menu {menu} {point:?}"
                );
            }
        }
        assert!(over > 20, "menu {menu}: only {over} points");
        host.apply_wheel(800.0, 300.0, 40.0, WINDOW.0, WINDOW.1);
        assert_ne!(
            host.editor_state().viewport,
            before,
            "the canvas still zooms"
        );
    }
}

/// Cost of a pointer move with a very long draft, in a release build:
/// `cargo test --release -p de-host-native --features gl-host --lib -- \
/// --ignored --nocapture long_draft_cursor_move`
#[test]
#[ignore = "a measurement, not a check"]
fn long_draft_cursor_move() {
    for (name, unit) in [
        ("one paragraph", "Move the card. "),
        ("lines", "Move the card\n"),
    ] {
        let draft: String = unit.chars().cycle().take(20_000).collect();
        let mut host = host(ChromeDensity::Comfortable, &draft);
        host.editor_state_mut().chat.focused = true;
        frame(&mut host);
        const MOVES: u32 = 200;
        let start = std::time::Instant::now();
        for step in 0..MOVES {
            host.apply_cursor_move(700.0 + step as f32, 940.0);
        }
        println!("{name}: {:?} per move", start.elapsed() / MOVES);
    }
}
