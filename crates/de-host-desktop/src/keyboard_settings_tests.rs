//! Keys while Settings is open: over Home and over the editor, nothing behind
//! the window answers them (#402).

use super::*;
use de_editor_core::agent_settings::{AgentSettingsTab, SettingsFocus};
use winit::keyboard::{Key, NamedKey};

fn chord(app: &mut DesktopApp, key: &str) {
    app.zoom_modifier = true;
    app.handle_key_pressed(&Key::Character(key.into()), None);
    app.zoom_modifier = false;
}

fn focus_nudge(app: &mut DesktopApp, text: &str) {
    let ui = &mut app.host.editor_state_mut().editor_ui;
    ui.agent_settings.tab = AgentSettingsTab::General;
    ui.agent_settings_open = true;
    ui.agent_settings.focus = Some(SettingsFocus::Nudge { large: false });
    ui.settings_input.set_text(text);
}

fn home_app() -> DesktopApp {
    let mut app = DesktopApp::new(None);
    let ui = &mut app.host.editor_state_mut().editor_ui;
    ui.home.visible = true;
    ui.home.insert_text("draft", 0);
    ui.home.select_all(0);
    app
}

/// The copied and cut text is the field's, not that of Home's prompt.
#[test]
fn the_clipboard_uses_the_settings_field_over_home() {
    let mut app = home_app();
    focus_nudge(&mut app, "12");
    assert!(app.host.apply_select_all());
    assert_eq!(app.host.input_copy_text().as_deref(), Some("12"));
    assert_eq!(app.host.input_cut_text().as_deref(), Some("12"));
    let ui = &app.host.editor_state().editor_ui;
    assert_eq!(ui.settings_input.text(), "");
    assert_eq!(ui.home.input.text(), "draft");

    // Without a focused field there is nothing to copy.
    let ui = &mut app.host.editor_state_mut().editor_ui;
    ui.agent_settings.focus = None;
    assert_eq!(app.host.input_copy_text(), None);
    app.host.editor_state_mut().editor_ui.agent_settings_open = false;
    assert_eq!(app.host.input_copy_text().as_deref(), Some("draft"));
}

#[test]
fn up_and_down_move_in_the_servers_json_over_home() {
    let mut app = home_app();
    let state = app.host.editor_state_mut();
    state.editor_ui.agent_settings_open = true;
    state.open_agent_mcp_json(true);
    let caret = |app: &DesktopApp| {
        let editing = &app.host.editor_state().editor_ui.shader_editing;
        editing.editor.as_ref().expect("open").input.caret()
    };
    app.handle_key_pressed(&Key::Named(NamedKey::ArrowDown), None);
    let down = caret(&app);
    app.handle_key_pressed(&Key::Named(NamedKey::ArrowUp), None);
    assert_ne!(down, caret(&app), "the caret changes its line");
}

#[test]
fn page_keys_leave_the_recent_list_behind_settings_alone() {
    let mut app = home_app();
    for n in 0..60 {
        let path = std::path::PathBuf::from(format!("/tmp/settings-keys-{n}.de"));
        app.host
            .editor_state_mut()
            .editor_ui
            .touch_recent_file(path.display().to_string(), n);
    }
    let page = |app: &DesktopApp| app.host.editor_state().editor_ui.home.recent_page;
    app.host.editor_state_mut().editor_ui.agent_settings_open = true;
    app.handle_key_pressed(&Key::Named(NamedKey::PageDown), None);
    assert_eq!(page(&app), 0);
    app.host.editor_state_mut().editor_ui.agent_settings_open = false;
    app.handle_key_pressed(&Key::Named(NamedKey::PageDown), None);
    assert_eq!(page(&app), 1, "Home alone still turns it");
}

/// Undo, redo and Delete, from the keys and from the menu.
#[test]
fn no_chord_changes_the_document_behind_settings() {
    use crate::menu::MenuAction;
    let mut app = DesktopApp::new(None);
    app.host.editor_state_mut().editor_ui.home.hide();
    let layers = |app: &DesktopApp| app.host.editor_state().active_children().len();
    let start = layers(&app);
    let id = de_editor_core::NodeId::new("n10");
    app.host.editor_state_mut().set_single_selection(id);
    assert!(app.host.apply_duplicate());
    let doubled = layers(&app);
    assert_ne!(start, doubled);
    for json in [false, true] {
        focus_nudge(&mut app, "5");
        if json {
            app.host.editor_state_mut().open_agent_mcp_json(true);
        }
        chord(&mut app, "z");
        app.apply_menu_action(MenuAction::Undo);
        assert_eq!(layers(&app), doubled, "undo, json {json}");
        app.host.editor_state_mut().editor_ui.agent_settings.focus = None;
        app.host.editor_state_mut().editor_ui.shader_editing.editor = None;
        app.handle_key_pressed(&Key::Named(NamedKey::Delete), None);
        app.handle_key_pressed(&Key::Named(NamedKey::Backspace), None);
        assert_eq!(layers(&app), doubled, "delete, json {json}");
    }
    app.host.editor_state_mut().editor_ui.agent_settings_open = false;
    chord(&mut app, "z");
    assert_eq!(layers(&app), start, "undo works once it is closed");
    app.host.editor_state_mut().editor_ui.agent_settings_open = true;
    app.apply_menu_action(MenuAction::Redo);
    assert_eq!(layers(&app), start, "redo");
}

/// Quitting right after typing a step keeps it.
#[test]
fn a_step_typed_before_quitting_is_saved() {
    crate::test_config_root::guard_user_config();
    let mut app = DesktopApp::new(None);
    app.persist_ui_pref_changes();
    focus_nudge(&mut app, "7");
    app.flush_settings_on_exit();
    let saved = app.last_saved_ui_prefs.expect("written");
    assert_eq!(saved.editor.nudge_px, 7);
}
