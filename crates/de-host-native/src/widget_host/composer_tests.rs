//! The composer over the canvas (#402) as the host places and drives it:
//! clear of the cards and the zoom pill at every window size, wider while
//! focused, and its bar wired to the chat's own actions.

use super::{CursorHint, WidgetHostNative};
use crate::backend::{NativeBackend, NativeFrameBackend};
use de_editor_core::agent_settings::ProviderConnectPhase;
use de_editor_core::chat::{AgentProvider, ModelEntry};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::{ChatMessage, LeftPanelTab, NodeId};
use de_editor_ui::widgets::host_canvas_geometry::{layer_panel_rect, property_panel_rect};
use de_editor_ui::widgets::{AIChatHit, AIChatPlaceholder};
use de_editor_ui::{Point2D, Rect};

const DOC: &str = r#"{"version":"1.0.0","children":[
    {"type":"rectangle","id":"box","name":"Box","x":40,"y":40,"width":80,"height":40}
]}"#;
/// The desktop's smallest window, one where both cards leave little room,
/// and a wide one.
const WINDOWS: [(f32, f32); 3] = [(640.0, 400.0), (1100.0, 700.0), (1600.0, 1000.0)];

fn host(density: ChromeDensity) -> WidgetHostNative {
    let mut host = WidgetHostNative::new();
    let document = jian_ops_schema::load_str(DOC).expect("fixture").value;
    *host.editor_state_mut() = de_editor_core::EditorState::from_document(document);
    let ui = &mut host.editor_state_mut().editor_ui;
    ui.chrome_density = density;
    ui.sidebar_open = false;
    host
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.origin.x < b.origin.x + b.size.x
        && b.origin.x < a.origin.x + a.size.x
        && a.origin.y < b.origin.y + b.size.y
        && b.origin.y < a.origin.y + a.size.y
}

#[test]
fn it_never_sits_under_a_card_or_the_zoom_pill() {
    for density in ChromeDensity::ALL {
        for (w, h) in WINDOWS {
            for cards in [false, true] {
                for focused in [false, true] {
                    let mut host = host(density);
                    let state = host.editor_state_mut();
                    state.editor_ui.sidebar_open = cards;
                    state.chat.focused = focused;
                    if cards {
                        state.set_single_selection(NodeId::new("box"));
                    }
                    let what = format!("{density:?} {w}x{h} cards {cards} focused {focused}");
                    let Some(rect) = host.ai_chat_rect(w, h) else {
                        // Two open cards fill the smallest window.
                        assert!(cards && w < 1000.0, "{what}: the composer is gone");
                        continue;
                    };
                    assert!(
                        rect.origin.x >= 0.0 && rect.origin.y >= 0.0,
                        "{what}: {rect:?}"
                    );
                    assert!(rect.origin.x + rect.size.x <= w, "{what}: {rect:?}");
                    let zoom = host.status_bar_rect(w, h).expect("zoom pill");
                    assert!(!overlap(rect, zoom), "{what}: over the zoom pill");
                    if cards {
                        let state = host.editor_state();
                        let left = layer_panel_rect(state, h);
                        let right = property_panel_rect(state, w, h);
                        assert!(!overlap(rect, left), "{what}: over the left card");
                        assert!(!overlap(rect, right), "{what}: over the inspector");
                    }
                }
            }
        }
    }
}

#[test]
fn the_canvas_keeps_the_pointer_beside_the_bar() {
    let window = (1600.0, 1000.0);
    let mut host = host(ChromeDensity::Compact);
    host.editor_state_mut().chat.focused = true;
    let rect = host.ai_chat_rect(window.0, window.1).expect("placed");
    let beside = (rect.origin.x + 4.0, rect.origin.y + 4.0);
    assert!(!host.chat_panel_surface_contains(beside.0, beside.1, window.0, window.1));
    assert!(host.over_canvas(beside.0, beside.1, window.0, window.1));
}

#[test]
fn a_press_on_the_text_focuses_and_a_press_on_the_canvas_blurs() {
    let window = (1600.0, 1000.0);
    let mut host = host(ChromeDensity::Compact);
    let text = point_in_window(&host, window, &AIChatHit::FocusInput).expect("on screen");
    assert!(host.apply_click(text.x, text.y, window.0, window.1));
    assert!(host.editor_state().chat.focused);
    host.apply_press(800.0, 300.0, window.0, window.1);
    assert!(!host.editor_state().chat.focused);
}

#[test]
fn new_chat_keeps_the_composer_ready_and_earlier_opens_the_list() {
    let window = (1600.0, 1000.0);
    let mut host = host(ChromeDensity::Comfortable);
    let chat = &mut host.editor_state_mut().chat;
    chat.messages.push(ChatMessage::user("Make a landing page"));
    chat.focused = true;
    let new_chat = point_in_window(&host, window, &AIChatHit::NewChat).expect("on screen");
    assert!(host.apply_click(new_chat.x, new_chat.y, window.0, window.1));
    let state = host.editor_state();
    assert!(state.chat.messages.is_empty() && state.chat.focused);
    assert_eq!(state.editor_ui.slides_panel.tab, LeftPanelTab::Layers);

    let earlier = point_in_window(&host, window, &AIChatHit::ToggleSessionMenu).expect("on screen");
    assert!(host.apply_click(earlier.x, earlier.y, window.0, window.1));
    let ui = &host.editor_state().editor_ui;
    assert_eq!(ui.slides_panel.tab, LeftPanelTab::Chat);
    assert!(ui.sidebar_open && ui.chat_session_menu_open);
}

#[test]
fn stop_ends_the_turn_and_stays_on_the_canvas() {
    let window = (1600.0, 1000.0);
    let mut host = host(ChromeDensity::Compact);
    host.editor_state_mut()
        .chat
        .messages
        .push(ChatMessage::assistant_streaming());
    let stop = point_in_window(&host, window, &AIChatHit::Stop).expect("on screen");
    assert_eq!(
        host.cursor_hint(stop.x, stop.y, window.0, window.1),
        CursorHint::Pointer
    );
    assert!(host.apply_click(stop.x, stop.y, window.0, window.1));
    let state = host.editor_state();
    assert!(
        state.chat.pending_stop_chat,
        "the running agent is told to stop"
    );
    assert_eq!(state.editor_ui.slides_panel.tab, LeftPanelTab::Layers);
}

#[test]
fn an_idle_composer_asks_for_no_frame() {
    let mut host = host(ChromeDensity::Compact);
    host.set_now_ms(10_000);
    assert_eq!(host.next_animation_deadline_ms(), None);
}

/// Its menus are far taller than the pill, so most of their rows lie
/// outside the chat's own rect: the press and the pointer must still find
/// them there, over the canvas.
#[test]
fn the_menus_above_the_pill_take_their_presses() {
    let window = (1600.0, 1000.0);
    for (name, rows) in [
        (
            "parallel agents",
            vec![
                AIChatHit::TogglePlusMenu,
                AIChatHit::ToggleParallelAgentsPicker,
                AIChatHit::SetParallelAgents(2),
            ],
        ),
        (
            "thinking",
            vec![AIChatHit::TogglePlusMenu, AIChatHit::CycleThinking],
        ),
        (
            "context",
            vec![AIChatHit::TogglePlusMenu, AIChatHit::ToggleContextPanel],
        ),
        (
            "model",
            vec![AIChatHit::ToggleModelPicker, AIChatHit::SelectModel(1)],
        ),
    ] {
        let mut host = host(ChromeDensity::Compact);
        host.last_viewport_w = window.0;
        host.last_viewport_h = window.1;
        let state = host.editor_state_mut();
        state.set_single_selection(NodeId::new("box"));
        let settings = &mut state.editor_ui.agent_settings;
        let claude = AgentProvider::ClaudeCode.index();
        settings.connected[claude] = true;
        settings.provider_connection[claude].phase = ProviderConnectPhase::Connected;
        state.chat.discovered_models = ["one", "two"]
            .map(|id| ModelEntry::new(AgentProvider::ClaudeCode, id, id))
            .into();
        state.rebuild_chat_models();
        let thinking = state.chat.thinking_mode;
        for row in rows {
            let point = point_in_window(&host, window, &row)
                .unwrap_or_else(|| panic!("{name}: {row:?} is not on screen"));
            assert_ne!(
                host.cursor_hint(point.x, point.y, window.0, window.1),
                CursorHint::Text,
                "{name}: the canvas or the draft must not answer for {row:?}"
            );
            assert!(host.apply_click(point.x, point.y, window.0, window.1));
        }
        let state = host.editor_state();
        assert_eq!(state.selection_count(), 1, "{name}: no press fell through");
        match name {
            "parallel agents" => assert_eq!(state.chat.agent_team_size, 2),
            "thinking" => assert_ne!(state.chat.thinking_mode, thinking),
            "context" => assert!(state.editor_ui.chat_context_panel_open),
            _ => assert_eq!(state.chat.selected_model, 1),
        }
    }
}

fn point_in_window(
    host: &WidgetHostNative,
    window: (f32, f32),
    wanted: &AIChatHit,
) -> Option<Point2D> {
    let rect = host.ai_chat_rect(window.0, window.1)?;
    let panel = AIChatPlaceholder::from_editor(host.editor_state());
    let columns = (0..(window.0 / 4.0) as usize).map(|x| x as f32 * 4.0);
    columns
        .flat_map(|x| (0..(window.1 / 4.0) as usize).map(move |y| Point2D::new(x, y as f32 * 4.0)))
        .find(|point| panel.hit_test(rect, *point).as_ref() == Some(wanted))
        .map(|point| Point2D::new(point.x + 2.0, point.y + 2.0))
}

/// End the running turn the way the desktop's pump does.
fn end_turn(host: &mut WidgetHostNative, reply: &str) {
    let chat = &mut host.editor_state_mut().chat;
    chat.pending_send = None;
    let last = chat.messages.last_mut().expect("a reply bubble");
    last.content = reply.into();
    last.streaming = false;
}

/// One painted frame, which is when the host looks at who watches the chat.
fn frame(host: &mut WidgetHostNative, window: (f32, f32)) {
    let mut backend = NativeBackend::with_dpi(1.0);
    let size = (window.0 as i32, window.1 as i32);
    let mut surface = skia_safe::surfaces::raster_n32_premul(size).expect("raster surface");
    let mut frame = NativeFrameBackend::new(&mut backend, surface.canvas());
    host.paint(&mut frame, window.0, window.1);
}

fn ready_to_send(density: ChromeDensity) -> WidgetHostNative {
    let mut host = host(density);
    let chat = &mut host.editor_state_mut().chat;
    chat.available_models = vec![ModelEntry::new(AgentProvider::ClaudeCode, "one", "one")];
    chat.set_input_text("Make it blue");
    chat.focused = true;
    host
}

#[test]
fn a_send_stays_on_the_canvas_and_the_bar_shows_at_once() {
    let window = (1600.0, 1000.0);
    for by_enter in [false, true] {
        for card_open in [false, true] {
            let mut host = ready_to_send(ChromeDensity::Compact);
            host.editor_state_mut().editor_ui.sidebar_open = card_open;
            let sent = if by_enter {
                host.apply_send()
            } else {
                let send = point_in_window(&host, window, &AIChatHit::Send).expect("on screen");
                host.apply_click(send.x, send.y, window.0, window.1)
            };
            assert!(sent);
            let state = host.editor_state();
            assert_eq!(state.chat.pending_send.as_deref(), Some("Make it blue"));
            assert_eq!(state.editor_ui.sidebar_open, card_open);
            assert_eq!(state.editor_ui.slides_panel.tab, LeftPanelTab::Layers);
            assert!(!state.chat.focused, "the canvas has the keyboard again");
            assert!(state.chat.input.text().is_empty());
            assert!(
                point_in_window(&host, window, &AIChatHit::Stop).is_some(),
                "the step and Stop, before any answer"
            );
        }
    }
}

#[test]
fn enter_in_the_pill_never_ends_a_running_turn() {
    let mut host = ready_to_send(ChromeDensity::Compact);
    assert!(host.apply_send());
    let chat = &mut host.editor_state_mut().chat;
    chat.pending_send = None;
    chat.set_input_text("And the footer");
    chat.focused = true;
    host.apply_send();
    let chat = &host.editor_state().chat;
    assert_eq!(chat.input.text(), "And the footer", "the draft waits");
    assert_eq!(chat.pending_send, None);
    assert!(chat.has_streaming_turn());
}

#[test]
fn enter_over_the_canvas_leaves_a_draft_in_the_pill_alone() {
    let mut host = ready_to_send(ChromeDensity::Compact);
    host.editor_state_mut().chat.focused = false;
    host.apply_send();
    let chat = &host.editor_state().chat;
    assert_eq!(chat.input.text(), "Make it blue");
    assert_eq!(chat.pending_send, None);
}

#[test]
fn a_press_beside_the_controls_keeps_a_draft_being_written_during_a_run() {
    let window = (1600.0, 1000.0);
    for density in ChromeDensity::ALL {
        let mut host = ready_to_send(density);
        assert!(host.apply_send());
        host.editor_state_mut().chat.set_input_text("And");
        host.editor_state_mut().chat.focused = true;
        frame(&mut host, window);
        let rect = host.ai_chat_rect(window.0, window.1).expect("on screen");
        let panel = AIChatPlaceholder::from_editor(host.editor_state());
        // The pill's own corner: under the field, beside every control.
        let beside = (0..rect.size.x as i32)
            .map(|x| Point2D::new(rect.origin.x + x as f32, rect.origin.y + rect.size.y - 3.0))
            .find(|at| {
                panel.surface_contains(rect, *at)
                    && matches!(
                        panel.hit_test(rect, *at),
                        Some(AIChatHit::Inside | AIChatHit::FocusInput)
                    )
            })
            .expect("a spot beside the controls");
        host.apply_press(beside.x, beside.y, window.0, window.1);
        assert!(host.editor_state().chat.focused, "{density:?}");
    }
}

#[test]
fn a_send_from_the_agent_tab_stays_there_with_focus() {
    let mut host = ready_to_send(ChromeDensity::Compact);
    host.editor_state_mut().editor_ui.enter_chat_tab();
    assert!(host.apply_send());
    let state = host.editor_state();
    assert_eq!(state.editor_ui.slides_panel.tab, LeftPanelTab::Chat);
    assert!(state.editor_ui.sidebar_open && state.chat.focused);
}

#[test]
fn a_reply_waits_on_the_canvas_and_opens_with_one_press() {
    let window = (1600.0, 1000.0);
    for reply in ["It is blue now.", "Which blue?", "error: no key"] {
        let mut host = ready_to_send(ChromeDensity::Comfortable);
        assert!(host.apply_send());
        frame(&mut host, window);
        end_turn(&mut host, reply);
        frame(&mut host, window);
        // Nothing left to animate once the answer stands there.
        host.set_now_ms(60_000);
        frame(&mut host, window);
        assert_eq!(host.next_animation_deadline_ms(), None, "{reply}");

        let open = point_in_window(&host, window, &AIChatHit::ToggleMaximize)
            .unwrap_or_else(|| panic!("{reply}: no way to it"));
        assert!(host.apply_click(open.x, open.y, window.0, window.1));
        let ui = &host.editor_state().editor_ui;
        assert!(ui.sidebar_open && ui.slides_panel.tab == LeftPanelTab::Chat);
        host.editor_state_mut().editor_ui.sidebar_open = false;
        frame(&mut host, window);
        assert_eq!(
            host.editor_state().reply_notice(),
            None,
            "read once is read"
        );
    }
}

#[test]
fn a_dismissed_reply_is_gone_and_the_canvas_stays() {
    let window = (1600.0, 1000.0);
    let mut host = ready_to_send(ChromeDensity::Compact);
    assert!(host.apply_send());
    end_turn(&mut host, "It is blue now.");
    frame(&mut host, window);
    let cross = point_in_window(&host, window, &AIChatHit::DismissReply).expect("on screen");
    assert!(host.apply_click(cross.x, cross.y, window.0, window.1));
    assert_eq!(host.editor_state().reply_notice(), None);
    assert!(!host.editor_state().editor_ui.sidebar_open);
}

#[test]
fn a_reply_in_another_chat_opens_that_chat() {
    let window = (1600.0, 1000.0);
    let mut host = ready_to_send(ChromeDensity::Compact);
    assert!(host.apply_send());
    end_turn(&mut host, "It is blue now.");
    host.editor_state_mut().chat.new_tab();
    frame(&mut host, window);
    let open = point_in_window(&host, window, &AIChatHit::ToggleMaximize).expect("on screen");
    assert!(host.apply_click(open.x, open.y, window.0, window.1));
    assert_eq!(host.editor_state().chat.active_index(), 0);
}

#[test]
fn a_permission_question_is_answered_on_the_pill() {
    use de_editor_core::agent_permission::{DestructiveAction, PermissionPrompt};
    let window = (1600.0, 1000.0);
    let mut host = ready_to_send(ChromeDensity::Compact);
    assert!(host.apply_send());
    let state = host.editor_state_mut();
    let action = DestructiveAction::DeleteLayer;
    let prompt = PermissionPrompt::new(state, 1, "delete_node", action, r#"{"nodeId":"box"}"#);
    state.chat.permission_prompt = Some(prompt);
    let allow =
        point_in_window(&host, window, &AIChatHit::AnswerPermission(true)).expect("on screen");
    assert!(host.apply_click(allow.x, allow.y, window.0, window.1));
    let state = host.editor_state();
    let decision = state
        .chat
        .permission_prompt
        .as_ref()
        .and_then(|p| p.decision);
    assert_eq!(decision, Some(true));
    assert!(!state.editor_ui.sidebar_open);
}

/// Cmd+J in the smallest window with the left panel open: the composer has no
/// room, so the keys go to the Agent tab instead of a field nobody sees.
#[test]
fn the_chat_chord_always_ends_in_a_field_on_screen() {
    let window = (640.0, 400.0);
    for density in ChromeDensity::ALL {
        for selected in [false, true] {
            for sidebar in [false, true] {
                let what = format!("{density:?} selected {selected} sidebar {sidebar}");
                let mut host = host(density);
                host.publish_viewport_geometry(window.0, window.1);
                let state = host.editor_state_mut();
                state.editor_ui.sidebar_open = sidebar;
                state.editor_ui.slides_panel.tab = LeftPanelTab::Layers;
                if selected {
                    state.set_single_selection(NodeId::new("box"));
                }
                assert!(host.apply_toggle_chat());
                assert!(host.editor_state().chat.focused, "{what}");
                assert!(host.ai_chat_rect(window.0, window.1).is_some(), "{what}");
                assert!(host.apply_text('a'));
                assert_eq!(host.editor_state().chat.input.text(), "a", "{what}");
            }
        }
    }
}

/// A click on the composer takes the keys from whichever field had them.
#[test]
fn a_click_on_the_composer_takes_the_keys_from_any_field() {
    let window = (1600.0, 1000.0);
    for field in ["variables search", "commit message", "component search"] {
        let mut host = host(ChromeDensity::Compact);
        let ui = &mut host.editor_state_mut().editor_ui;
        match field {
            "variables search" => {
                ui.variables_panel_open = true;
                ui.variables_search_focus = true;
            }
            "commit message" => {
                ui.git_panel.open = true;
                ui.git_panel.commit_focused = true;
            }
            _ => ui.component_browser_search_focused = true,
        }
        let text = point_in_window(&host, window, &AIChatHit::FocusInput).expect("on screen");
        host.apply_press(text.x, text.y, window.0, window.1);
        host.apply_click(text.x, text.y, window.0, window.1);
        assert!(host.editor_state().chat.focused, "{field}");
        assert!(host.apply_text('a'));
        assert_eq!(host.editor_state().chat.input.text(), "a", "{field}");
    }
}
