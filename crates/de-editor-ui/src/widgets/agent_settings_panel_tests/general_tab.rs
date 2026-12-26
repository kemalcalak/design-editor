//! The General page: every row's control, by what a press on it does.

use super::*;
use crate::widgets::agent_settings_general::SYSTEM_THEME_KNOWN;
use de_editor_core::editor_prefs::{AgentCursorSize, EditorSwitch};
use de_editor_core::{PencilCursorStyle, PencilSmoothing, ThemeMode, UpdateStatus};

fn both(test: impl Fn(EditorState)) {
    for density in ChromeDensity::ALL {
        test(state_on(AgentSettingsTab::General, density));
    }
}

#[test]
fn every_switch_flips_what_its_row_names() {
    both(|mut state| {
        for switch in [
            EditorSwitch::Animations,
            EditorSwitch::WheelZooms,
            EditorSwitch::InvertWheelZoom,
            EditorSwitch::AgentCursorName,
        ] {
            let before = state.editor_ui.prefs;
            press(&mut state, AgentSettingsHit::ToggleEditorPref(switch));
            let after = state.editor_ui.prefs;
            assert_ne!(after.is_on(switch), before.is_on(switch));
            let mut expected = before;
            expected.toggle(switch);
            assert_eq!(after, expected, "nothing else changed");
        }
        let flags = |state: &EditorState| {
            let settings = &state.editor_ui.agent_settings;
            [
                state.editor_ui.browser_live.live_pages(),
                settings.confirm_destructive_agent_actions,
                settings.auto_update_enabled,
                settings.experimental_features_enabled,
            ]
        };
        for (index, hit) in [
            AgentSettingsHit::ToggleLivePages,
            AgentSettingsHit::ToggleConfirmAgentActions,
            AgentSettingsHit::ToggleAutoUpdate,
            AgentSettingsHit::ToggleExperimental,
        ]
        .into_iter()
        .enumerate()
        {
            let mut expected = flags(&state);
            expected[index] = !expected[index];
            press(&mut state, hit);
            assert_eq!(flags(&state), expected, "{hit:?}");
        }
    });
}

#[test]
fn every_segment_picks_its_value() {
    both(|mut state| {
        let system = SYSTEM_THEME_KNOWN.then_some(None);
        let modes = [Some(ThemeMode::Light), Some(ThemeMode::Dark)];
        for mode in system.into_iter().chain(modes) {
            press(&mut state, AgentSettingsHit::SelectThemeMode(mode));
            let ui = &state.editor_ui;
            assert_eq!(ui.prefs.theme_follows_system, mode.is_none());
            if let Some(mode) = mode {
                assert_eq!(ui.theme_mode, mode);
            }
        }
        for level in PencilSmoothing::ALL {
            press(&mut state, AgentSettingsHit::SelectPencilSmoothing(level));
            assert_eq!(state.editor_ui.pencil_smoothing, level);
        }
        for size in AgentCursorSize::ALL {
            press(&mut state, AgentSettingsHit::SelectAgentCursorSize(size));
            assert_eq!(state.editor_ui.prefs.agent_cursor_size, size);
        }
        for size in de_editor_core::editor_prefs::ChatTextSize::ALL {
            press(&mut state, AgentSettingsHit::SelectChatTextSize(size));
            assert_eq!(state.editor_ui.prefs.chat_text_size, size);
        }
        for style in PencilCursorStyle::ALL {
            press(&mut state, AgentSettingsHit::SelectPencilCursor(style));
            assert_eq!(state.editor_ui.pencil_cursor_style, style);
        }
        for density in ChromeDensity::ALL {
            press(&mut state, AgentSettingsHit::SelectDensity(density));
            assert_eq!(state.editor_ui.chrome_density, density);
        }
    });
}

/// The Language list hangs from its select, stays inside the window and
/// takes the press before the rows under it.
#[test]
fn the_language_list_opens_picks_and_closes() {
    both(|mut state| {
        press(&mut state, AgentSettingsHit::ToggleLanguageMenu);
        assert!(state.editor_ui.agent_settings.language_menu.open);
        let french = AgentSettingsHit::SelectLanguage(de_i18n::Locale::Fr);
        press(&mut state, french);
        assert_eq!(state.editor_ui.locale, de_i18n::Locale::Fr);
        assert!(!state.editor_ui.agent_settings.language_menu.open);
        assert_eq!(reach(&mut state, french), None, "closed");
        let (_, backend) = painted(&state, 0);
        assert!(backend.text_at("Français").is_some(), "the select says so");
    });
}

#[test]
fn a_step_field_takes_the_caret_and_shows_its_number() {
    both(|mut state| {
        state.editor_ui.prefs.nudge_large_px = 40;
        let field = AgentSettingsHit::FocusNudge { large: true };
        let at = reach(&mut state, field).expect("on the page");
        let (_, backend) = painted(&state, 0);
        let number = backend.text_at("40").expect("the step");
        assert!((number.y - at.y).abs() < 24.0);
        press(&mut state, field);
        assert_eq!(
            state.editor_ui.agent_settings.focus,
            Some(SettingsFocus::Nudge { large: true })
        );
        assert_eq!(state.editor_ui.settings_input.text(), "40");
        let ink = AgentSettingsPanel::for_editor(&state).theme.foreground;
        assert_eq!(painted(&state, 100).1.carets(ink).len(), 1);
        assert!(painted(&state, 500).1.carets(ink).is_empty());
    });
}

#[test]
fn check_now_runs_the_release_probe_while_no_update_is_known() {
    for status in [
        UpdateStatus::Idle,
        UpdateStatus::UpToDate,
        UpdateStatus::Error,
    ] {
        let mut state = state_on(AgentSettingsTab::General, ChromeDensity::Compact);
        state.editor_ui.update_status = status;
        press(&mut state, AgentSettingsHit::CheckUpdatesButton);
        assert_eq!(state.editor_ui.update_status, UpdateStatus::Checking);
        assert_eq!(
            state.editor_ui.pending_update_action,
            Some(de_editor_core::UpdateAction::Check)
        );
        let check = AgentSettingsHit::CheckUpdatesButton;
        assert_eq!(reach(&mut state, check), None, "hidden while it runs");
    }
    let mut state = state_on(AgentSettingsTab::General, ChromeDensity::Compact);
    state.editor_ui.update_status = UpdateStatus::Available {
        version: "9.8.7".into(),
    };
    assert_eq!(
        reach(&mut state, AgentSettingsHit::CheckUpdatesButton),
        None
    );
}
