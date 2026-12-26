//! Hover tracking across the modal's buttons, switches and menus.
//!
//! Split out of `agent_settings_tests.rs` to keep every file under the
//! repo's 800-line cap.

use super::*;

fn hover(host: &mut WidgetHostNative, hit: AgentSettingsHit) {
    let point = find_hit(host, hit).unwrap_or_else(|| panic!("{hit:?} is on the page"));
    assert!(
        host.update_agent_settings_hover(point.x, point.y),
        "{hit:?}"
    );
}

fn settings(host: &WidgetHostNative) -> &de_editor_core::agent_settings::AgentSettings {
    &host.editor_state().editor_ui.agent_settings
}

#[test]
fn image_settings_button_hover_tracks_cursor() {
    each_surface(AgentSettingsTab::Images, |host| {
        let state = &mut host.editor_state_mut().editor_ui.agent_settings;
        state.images_advanced_open = true;
        state.openverse_client_id = "client".into();
        hover(host, AgentSettingsHit::TestImageSearch);
        assert!(settings(host).hover_image_search_test_button);
        hover(host, AgentSettingsHit::AddGenConfig);
        assert!(settings(host).hover_image_gen_add_button);
        assert!(!settings(host).hover_image_search_test_button);
    });
}

#[test]
fn image_provider_menu_option_hover_tracks_cursor() {
    each_surface(AgentSettingsTab::Images, |host| {
        let state = &mut host.editor_state_mut().editor_ui.agent_settings;
        state.add_image_gen_profile();
        state.focus = Some(SettingsFocus::ImageGenProfile {
            index: 0,
            field: ImageGenField::Name,
        });
        state.image_gen_provider_menu_open = Some(0);
        let (index, provider) = (0, ImageGenProvider::Replicate);
        hover(
            host,
            AgentSettingsHit::SelectGenProvider { index, provider },
        );
        assert_eq!(
            settings(host).hover_image_gen_provider_option,
            Some((index, provider))
        );
    });
}

#[test]
fn a_button_without_a_field_of_its_own_tracks_the_cursor_too() {
    each_surface(AgentSettingsTab::Mcp, |host| {
        let action = de_editor_core::agent_mcp_servers::AgentMcpAction::EditJson;
        hover(host, AgentSettingsHit::AgentMcp(action));
        let button = AgentSettingsButton::AgentMcp(action);
        assert_eq!(settings(host).hover_button, Some(button));
        host.update_agent_settings_hover(1.0, 1.0);
        assert_eq!(settings(host).hover_button, None);
    });
}
