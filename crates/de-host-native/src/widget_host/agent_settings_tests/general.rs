//! The General page through the host: presses, typing, the wheel and Escape,
//! over the editor and over Home, in both densities.

use super::*;
use de_editor_core::editor_prefs::{AgentCursorSize, EditorSwitch};
use de_editor_core::Locale;

#[test]
fn a_step_is_typed_and_committed() {
    each_surface(AgentSettingsTab::General, |host| {
        click(host, AgentSettingsHit::FocusNudge { large: false });
        assert!(host.apply_select_all());
        type_text(host, "8");
        assert!(host.apply_send(), "Enter");
        assert_eq!(host.editor_state().editor_ui.prefs.nudge_px, 8);

        // A press on the other field commits this one, and only digits go in.
        click(host, AgentSettingsHit::FocusNudge { large: true });
        assert!(host.apply_select_all());
        host.apply_text('x');
        type_text(host, "100");
        click(host, AgentSettingsHit::FocusNudge { large: false });
        let prefs = &host.editor_state().editor_ui.prefs;
        assert_eq!((prefs.nudge_px, prefs.nudge_large_px), (8, 100));

        // Escape leaves the field as it was, then closes the window.
        assert!(host.apply_select_all());
        type_text(host, "5");
        assert!(host.apply_escape());
        assert_eq!(host.editor_state().editor_ui.prefs.nudge_px, 8);
        assert!(host.editor_state().editor_ui.agent_settings_open);
        assert!(host.apply_escape());
        assert!(!host.editor_state().editor_ui.agent_settings_open);
    });
}

#[test]
fn the_controls_answer_a_click() {
    each_surface(AgentSettingsTab::General, |host| {
        click(
            host,
            AgentSettingsHit::ToggleEditorPref(EditorSwitch::WheelZooms),
        );
        assert!(host.editor_state().editor_ui.prefs.wheel_zooms);
        let large = AgentCursorSize::Large;
        click(host, AgentSettingsHit::SelectAgentCursorSize(large));
        assert_eq!(host.editor_state().editor_ui.prefs.agent_cursor_size, large);
    });
}

#[test]
fn the_language_list_scrolls_hovers_picks_and_escapes() {
    each_surface(AgentSettingsTab::General, |host| {
        let menu = |host: &WidgetHostNative| {
            let settings = &host.editor_state().editor_ui.agent_settings;
            settings.language_menu.clone()
        };
        click(host, AgentSettingsHit::ToggleLanguageMenu);
        assert!(menu(host).open);
        // Escape closes the list before the window.
        assert!(host.apply_escape());
        assert!(!menu(host).open);
        assert!(host.editor_state().editor_ui.agent_settings_open);

        click(host, AgentSettingsHit::ToggleLanguageMenu);
        let french = AgentSettingsHit::SelectLanguage(Locale::Fr);
        let at = find_hit(host, french).expect("in the list");
        host.update_agent_settings_hover(at.x, at.y);
        let row = Locale::ALL.iter().position(|l| *l == Locale::Fr);
        assert_eq!(menu(host).hover, row);
        click(host, french);
        assert_eq!(host.editor_state().editor_ui.locale, Locale::Fr);
        assert!(!menu(host).open);
    });
}

/// Over Home the focused field takes every key, not the prompt behind it.
#[test]
fn a_focused_field_keeps_delete_and_ime_text_from_homes_prompt() {
    let field = AgentSettingsHit::FocusNudge { large: true };
    each_surface(AgentSettingsTab::General, |host| {
        host.editor_state_mut()
            .editor_ui
            .home
            .insert_text("draft", 0);
        click(host, field);
        assert!(host.apply_select_all());
        assert!(host.apply_delete());
        assert!(host.apply_ime_commit("25"));
        assert!(host.apply_send());
        let ui = &host.editor_state().editor_ui;
        assert_eq!(ui.prefs.nudge_large_px, 25);
        assert_eq!(ui.home.input.text(), "draft");
    });
}

/// With animations off a layout change is there at once.
#[test]
fn animations_off_leaves_layout_changes_without_a_transition() {
    for animations in [true, false] {
        let mut host = WidgetHostNative::new();
        let doc = jian_ops_schema::load_str(
            r#"{"version":"1.0.0","children":[
              {"type":"rectangle","id":"a","x":0,"y":0,"width":10,"height":10}
            ]}"#,
        )
        .unwrap()
        .value;
        *host.editor_state_mut() = de_editor_core::EditorState::from_document(doc);
        host.editor_state_mut().editor_ui.prefs.animations = animations;
        let id = de_editor_core::NodeId::new("a");
        let from = de_editor_ui::Rect::xywh(200.0, 0.0, 10.0, 10.0);
        host.start_layout_transition_from_bounds(&id, from);
        assert_eq!(host.layout_transition.is_some(), animations);
    }
}
