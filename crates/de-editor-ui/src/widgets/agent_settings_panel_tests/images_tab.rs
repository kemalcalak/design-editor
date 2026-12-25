//! The Images page: the search credentials and the generation profiles.

use super::*;

fn both(test: impl Fn(EditorState)) {
    for density in ChromeDensity::ALL {
        test(state_on(AgentSettingsTab::Images, density));
    }
}

fn open_profile(state: &mut EditorState) {
    let settings = &mut state.editor_ui.agent_settings;
    settings.add_image_gen_profile();
    settings.focus = Some(SettingsFocus::ImageGenProfile {
        index: 0,
        field: ImageGenField::Name,
    });
}

#[test]
fn the_search_credentials_open_focus_and_test() {
    both(|mut state| {
        let id = AgentSettingsHit::FocusSearchField(ImageSearchField::ClientId);
        assert_eq!(reach(&mut state, id), None, "folded away");
        press(&mut state, AgentSettingsHit::ToggleImagesAdvanced);
        for field in [ImageSearchField::ClientId, ImageSearchField::ClientSecret] {
            assert!(reach(&mut state, AgentSettingsHit::FocusSearchField(field)).is_some());
        }
        assert!(reach(&mut state, AgentSettingsHit::OpenImageRegisterLink).is_some());
        // Test needs something to test, and runs once at a time.
        let test = AgentSettingsHit::TestImageSearch;
        assert_eq!(reach(&mut state, test), None);
        state.editor_ui.agent_settings.openverse_client_id = "client".into();
        assert!(reach(&mut state, test).is_some());
        state.editor_ui.agent_settings.images_search_test_status = ImageTestStatus::Testing;
        assert_eq!(reach(&mut state, test), None);
    });
}

#[test]
fn a_profile_opens_and_every_part_of_it_answers() {
    both(|mut state| {
        press(&mut state, AgentSettingsHit::AddGenConfig);
        for hit in [
            AgentSettingsHit::SetActiveGenConfig(0),
            AgentSettingsHit::ToggleGenConfigEditor(0),
            AgentSettingsHit::RemoveGenConfig(0),
        ] {
            assert!(reach(&mut state, hit).is_some(), "{hit:?}");
        }
        state.editor_ui.agent_settings.focus = Some(SettingsFocus::ImageGenProfile {
            index: 0,
            field: ImageGenField::Name,
        });
        for field in [
            ImageGenField::Name,
            ImageGenField::ApiKey,
            ImageGenField::Model,
            ImageGenField::BaseUrl,
        ] {
            let hit = AgentSettingsHit::FocusGenConfig { index: 0, field };
            assert!(reach(&mut state, hit).is_some(), "{hit:?}");
        }
        let test = AgentSettingsHit::TestGenConfig(0);
        state.editor_ui.agent_settings.image_gen_profiles[0].api_key = "sk-test".into();
        assert!(reach(&mut state, test).is_some());
        state.editor_ui.agent_settings.image_gen_profiles[0].test_status = ImageTestStatus::Testing;
        assert_eq!(reach(&mut state, test), None);

        press(&mut state, AgentSettingsHit::ToggleGenProviderMenu(0));
        let pick = AgentSettingsHit::SelectGenProvider {
            index: 0,
            provider: ImageGenProvider::Replicate,
        };
        assert!(reach(&mut state, pick).is_some());
    });
}

#[test]
fn the_page_grows_with_its_profiles() {
    both(|mut state| {
        let height =
            |state: &EditorState| AgentSettingsPanel::for_editor(state).content_height_at(640.0);
        let empty = height(&state);
        state.editor_ui.agent_settings.add_image_gen_profile();
        state.editor_ui.agent_settings.add_image_gen_profile();
        let folded = height(&state);
        assert!(folded > empty);
        state.editor_ui.agent_settings.focus = Some(SettingsFocus::ImageGenProfile {
            index: 1,
            field: ImageGenField::Name,
        });
        assert!(height(&state) > folded);
    });
}

#[test]
fn a_focused_field_blinks_its_caret_and_keeps_the_hint_clear_of_it() {
    both(|mut state| {
        state.editor_ui.agent_settings.images_advanced_open = true;
        let ink = AgentSettingsPanel::for_editor(&state).theme.foreground;
        open_profile(&mut state);
        for focus in [
            SettingsFocus::ImageSearch(ImageSearchField::ClientSecret),
            SettingsFocus::ImageGenProfile {
                index: 0,
                field: ImageGenField::BaseUrl,
            },
        ] {
            state.editor_ui.agent_settings.focus = Some(focus);
            state.editor_ui.settings_input.set_text("");
            state.editor_ui.settings_input.set_caret(0, 0);
            let (_, on) = painted(&state, 100);
            let carets = on.carets(ink);
            assert_eq!(carets.len(), 1, "{focus:?}");
            let caret = carets[0];
            let hint = on.texts.iter().find(|(_, at)| {
                at.y > caret.origin.y
                    && at.y < caret.origin.y + caret.size.y + 4.0
                    && at.x > caret.origin.x
            });
            if let Some((hint, at)) = hint {
                assert!(at.x >= caret.origin.x + 4.0, "{hint:?} touches the caret");
            }
            assert!(painted(&state, 500).1.carets(ink).is_empty());
        }
    });
}
