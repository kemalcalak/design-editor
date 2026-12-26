//! Every key and every menu item, pressed with Settings open: nothing behind
//! the window answers (#402). The presses are generated, and the menu items
//! come from an exhaustive match, so a new shortcut is covered by itself.

use super::*;
use crate::menu::{MenuAction, PathMenuOp};
use crate::system_clipboard::RecordingClipboard;
use de_editor_core::agent_settings::{AgentSettingsTab, SettingsFocus};
use de_editor_core::command_palette::PaletteCommand;
use de_editor_core::copy_as::CopyAsFormat;
use de_editor_core::NodeId;
use winit::keyboard::{Key, NamedKey};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Focus {
    None,
    Field,
    Json,
}

/// The held modifiers: Cmd/Ctrl, Shift, Alt.
type Held = (bool, bool, bool);

/// The editor with two layers selected and something to undo, redo and paste;
/// over Home when asked.
fn app(home: bool) -> DesktopApp {
    let mut app = DesktopApp::new(None);
    app.clipboard = Box::new(RecordingClipboard::default());
    app.host.editor_state_mut().editor_ui.home.hide();
    app.host
        .editor_state_mut()
        .set_single_selection(NodeId::new("n10"));
    assert!(app.host.apply_copy());
    assert!(app.host.apply_duplicate());
    assert!(app.host.apply_duplicate());
    assert!(app.host.apply_undo());
    let copy = app.host.editor_state().selection.anchor.clone();
    let state = app.host.editor_state_mut();
    if copy != NodeId::new("n10") {
        state.toggle_selection(NodeId::new("n10"));
    }
    state.editor_ui.home.visible = home;
    app
}

fn open_settings(app: &mut DesktopApp, focus: Focus) {
    let ui = &mut app.host.editor_state_mut().editor_ui;
    ui.agent_settings_open = true;
    ui.agent_settings.tab = AgentSettingsTab::General;
    ui.agent_settings.focus = None;
    ui.shader_editing.editor = None;
    match focus {
        Focus::None => {}
        Focus::Field => {
            ui.agent_settings.focus = Some(SettingsFocus::Nudge { large: false });
            ui.settings_input.set_text("5");
        }
        Focus::Json => app.host.editor_state_mut().open_agent_mcp_json(true),
    }
}

/// The document and everything on screen but Settings itself.
fn behind(app: &DesktopApp) -> String {
    let state = app.host.editor_state();
    let mut ui = state.editor_ui.clone();
    let blank = de_editor_core::EditorUiState::default();
    ui.agent_settings_open = false;
    ui.agent_settings = blank.agent_settings;
    ui.settings_input = blank.settings_input;
    ui.shader_editing = blank.shader_editing;
    ui.prefs = blank.prefs;
    format!(
        "{:?}",
        (
            &state.doc,
            &state.selection,
            state.tool,
            &state.viewport,
            (state.history.past.len(), state.history.future.len()),
            &state.ui,
            ui,
            (state.chat.focused, state.chat.input.text()),
            (state.chat.tab_count(), state.chat.messages.len()),
            (app.host.preview_active(), app.host.rename_layers_open()),
        )
    )
}

fn press(app: &mut DesktopApp, key: &Key, (cmd, shift, alt): Held) {
    (app.zoom_modifier, app.shift_modifier, app.alt_modifier) = (cmd, shift, alt);
    let text = match key {
        Key::Character(ch) => Some(ch.to_string()),
        _ => None,
    };
    app.handle_key_pressed(key, text.as_deref());
    (app.zoom_modifier, app.shift_modifier, app.alt_modifier) = (false, false, false);
}

/// Every key of the editor's tables under every set of modifiers.
fn every_press() -> Vec<(Key, Held)> {
    use NamedKey as N;
    let named = [
        N::Backspace,
        N::Delete,
        N::Enter,
        N::Tab,
        N::Space,
        N::ArrowLeft,
        N::ArrowRight,
        N::ArrowUp,
        N::ArrowDown,
        N::Home,
        N::End,
        N::PageUp,
        N::PageDown,
    ];
    let typed = ('!'..='~').map(|c| Key::Character(c.to_string().into()));
    let keys: Vec<Key> = named.into_iter().map(Key::Named).chain(typed).collect();
    let mut presses = Vec::new();
    for bits in 0..8 {
        let held = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
        presses.extend(keys.iter().map(|key| (key.clone(), held)));
    }
    presses
}

/// What passes and leaves the window or asks for a file.
fn passes_through(key: &Key, held: Held) -> bool {
    let Key::Character(ch) = key else {
        return false;
    };
    match held {
        (true, shift, false) => ch.eq_ignore_ascii_case("s") || (ch == "," && !shift),
        _ => false,
    }
}

#[test]
fn no_key_reaches_what_settings_covers() {
    for home in [false, true] {
        for focus in [Focus::None, Focus::Field, Focus::Json] {
            let mut app = app(home);
            open_settings(&mut app, focus);
            let before = behind(&app);
            for (key, held) in every_press() {
                if passes_through(&key, held) {
                    continue;
                }
                open_settings(&mut app, focus);
                press(&mut app, &key, held);
                assert!(
                    behind(&app) == before,
                    "{key:?} {held:?}, home {home}, {focus:?}"
                );
            }
        }
    }
}

/// Every menu item once. The match has no wildcard: a new item does not
/// compile until it is in the walk.
fn every_menu_action() -> Vec<MenuAction> {
    use MenuAction as A;
    let next = |action: MenuAction| {
        Some(match action {
            A::Home => A::New,
            A::New => A::Open,
            A::Open => A::OpenRecent(0),
            A::OpenRecent(_) => A::Save,
            A::Save => A::SaveAs,
            A::SaveAs => A::SaveAsTemplate,
            A::SaveAsTemplate => A::Export,
            A::Export => A::Undo,
            A::Undo => A::Redo,
            A::Redo => A::Cut,
            A::Cut => A::Copy,
            A::Copy => A::Paste,
            A::Paste => A::SelectAll,
            A::SelectAll => A::Duplicate,
            A::Duplicate => A::Group,
            A::Group => A::Ungroup,
            A::Ungroup => A::RenameLayers,
            A::RenameLayers => A::FindLayers,
            A::FindLayers => A::CommandPalette,
            A::CommandPalette => A::PathOp(PathMenuOp::ALL[0]),
            A::PathOp(op) => {
                let at = PathMenuOp::ALL.iter().position(|other| *other == op);
                match PathMenuOp::ALL.get(at.expect("listed") + 1) {
                    Some(op) => A::PathOp(*op),
                    None => A::ToggleFullscreen,
                }
            }
            A::ToggleFullscreen => A::Present,
            A::Present => A::TogglePrototypeLinks,
            A::TogglePrototypeLinks => A::TogglePixelGridSnap,
            A::TogglePixelGridSnap => A::TogglePixelGrid,
            A::TogglePixelGrid => A::CopyAs(CopyAsFormat::Png),
            A::CopyAs(CopyAsFormat::Png) => A::CopyAs(CopyAsFormat::Svg),
            A::CopyAs(CopyAsFormat::Svg) => A::ToggleGitPanel,
            A::ToggleGitPanel => A::ToggleDesignMdPanel,
            A::ToggleDesignMdPanel => A::ToggleComponentBrowserPanel,
            A::ToggleComponentBrowserPanel => A::Quit,
            A::Quit => A::CheckUpdates,
            A::CheckUpdates => A::OpenGithub,
            A::OpenGithub => return None,
        })
    };
    std::iter::successors(Some(A::Home), |action| next(*action)).collect()
}

/// Items that act on the app or its window, ask for a file or reach the
/// network: they are let through, and not run here.
fn is_app_level(action: MenuAction) -> bool {
    use MenuAction as A;
    matches!(
        action,
        A::Save | A::SaveAs | A::ToggleFullscreen | A::Quit | A::CheckUpdates | A::OpenGithub
    )
}

#[test]
fn no_menu_item_reaches_what_settings_covers() {
    for home in [false, true] {
        for focus in [Focus::None, Focus::Field, Focus::Json] {
            let mut app = app(home);
            open_settings(&mut app, focus);
            let before = behind(&app);
            for action in every_menu_action() {
                open_settings(&mut app, focus);
                if is_app_level(action) {
                    assert!(!app.settings_blocks_menu(action), "{action:?}");
                    continue;
                }
                app.apply_menu_action(action);
                assert!(behind(&app) == before, "{action:?}, home {home}, {focus:?}");
            }
        }
    }
}

/// `⌘⇧Z` as a key press.
fn mac_chord(chord: &str) -> (Key, Held) {
    let mut held = (false, false, false);
    let mut key = None;
    for c in chord.chars() {
        match c {
            '⌘' => held.0 = true,
            '⇧' => held.1 = true,
            '⌥' => held.2 = true,
            '⌫' => key = Some(Key::Named(NamedKey::Backspace)),
            '↩' => key = Some(Key::Named(NamedKey::Enter)),
            c => key = Some(Key::Character(c.to_lowercase().to_string().into())),
        }
    }
    (key.expect("a key"), held)
}

/// The same chords, straight after Settings closed.
#[test]
fn every_shortcut_works_again_once_settings_is_closed() {
    use PaletteCommand as C;
    let mut silent = Vec::new();
    for command in C::ALL {
        let chord = command.spec().mac;
        // These ask for a file.
        let asks = [C::OpenFile, C::Save, C::SaveAs, C::ExportImage].contains(&command);
        if chord.is_empty() || asks {
            continue;
        }
        let mut app = app(false);
        match command {
            // The tool in hand is Select.
            C::ToolSelect => app.host.apply_set_tool(de_editor_core::Tool::Hand),
            C::Ungroup => assert!(app.host.apply_group()),
            C::OutlineStroke => {
                let state = app.host.editor_state_mut();
                assert!(state.set_selected_color(false, "#000000"));
            }
            _ => {}
        }
        let (key, held) = mac_chord(chord);
        open_settings(&mut app, Focus::None);
        let before = behind(&app);
        press(&mut app, &key, held);
        if command == C::Settings {
            assert!(!app.host.settings_open());
            continue;
        }
        assert!(behind(&app) == before, "{command:?} over Settings");
        assert!(app.host.apply_toggle_agent_settings());
        assert!(!app.host.settings_open());
        let before = behind(&app);
        press(&mut app, &key, held);
        if behind(&app) == before {
            silent.push(command);
        }
    }
    assert_eq!(silent, [], "no effect after closing");
}

/// A file dropped on the window lands neither on the canvas nor in the chat.
#[test]
fn a_dropped_file_waits_until_settings_is_closed() {
    let dir = std::env::temp_dir().join(format!("de-settings-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("photo.png");
    let png = skia_safe::surfaces::raster_n32_premul((4, 4))
        .expect("surface")
        .image_snapshot()
        .encode(None, skia_safe::EncodedImageFormat::PNG, 100)
        .expect("encodes");
    std::fs::write(&file, png.as_bytes()).expect("written");
    let mut app = app(false);
    open_settings(&mut app, Focus::None);
    let before = behind(&app);
    app.on_dropped_file(file.clone());
    assert!(behind(&app) == before);
    app.host.apply_toggle_agent_settings();
    let before = behind(&app);
    app.on_dropped_file(file);
    assert!(behind(&app) != before, "the canvas takes it again");
    std::fs::remove_dir_all(&dir).ok();
}

/// Composed text with no field to go to is dropped, not typed behind.
#[test]
fn composed_text_stays_out_of_what_settings_covers() {
    let mut app = app(false);
    app.host.editor_state_mut().chat.focus_input_at_end(0);
    open_settings(&mut app, Focus::None);
    assert!(app.settings_blocks_typing());
    open_settings(&mut app, Focus::Field);
    assert!(!app.settings_blocks_typing());
}
