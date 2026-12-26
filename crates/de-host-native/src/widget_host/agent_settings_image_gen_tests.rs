use super::agent_settings_tests::{find_hit, press_hit};
use super::WidgetHostNative;
use de_editor_core::agent_settings::{
    AgentSettingsTab, ImageGenField, ImageGenProvider, ImageTestStatus, SettingsFocus,
};
use de_editor_core::{AgentSettingsButton, ButtonPressTarget};
use de_editor_ui::widgets::agent_settings_panel::{
    close_button_rect, AgentSettingsHit, AgentSettingsPanel,
};

const VIEWPORT_W: f32 = 1200.0;
const VIEWPORT_H: f32 = 1000.0;

#[test]
fn image_generation_profile_test_tracks_testing_status_like_ts() {
    let mut host = WidgetHostNative::new();
    host.editor_state_mut().editor_ui.agent_settings.tab = AgentSettingsTab::Images;
    host.editor_state_mut()
        .editor_ui
        .agent_settings
        .add_image_gen_profile();
    host.editor_state_mut()
        .editor_ui
        .agent_settings
        .image_gen_profiles[0]
        .api_key = "sk-test".into();
    host.editor_state_mut().editor_ui.agent_settings.focus = Some(SettingsFocus::ImageGenProfile {
        index: 0,
        field: ImageGenField::Name,
    });

    assert!(press_hit(&mut host, AgentSettingsHit::TestGenConfig(0)));

    let profile = &host
        .editor_state()
        .editor_ui
        .agent_settings
        .image_gen_profiles[0];
    assert_eq!(profile.test_status, ImageTestStatus::Testing);
    assert_eq!(
        host.editor_state().editor_ui.pressed_button,
        Some(ButtonPressTarget::AgentSettings(
            AgentSettingsButton::ImageProfileTest(0)
        ))
    );

    assert!(host.apply_release_with_viewport(VIEWPORT_W, VIEWPORT_H));
    assert_eq!(host.editor_state().editor_ui.pressed_button, None);
}

#[test]
fn image_generation_profile_hover_tracks_controls_and_close() {
    let mut host = WidgetHostNative::new();
    host.publish_viewport_geometry(VIEWPORT_W, VIEWPORT_H);
    let settings = &mut host.editor_state_mut().editor_ui.agent_settings;
    settings.tab = AgentSettingsTab::Images;
    settings.add_image_gen_profile();
    settings.image_gen_profiles[0].api_key = "fixture-key".into();
    settings.focus = Some(SettingsFocus::ImageGenProfile {
        index: 0,
        field: ImageGenField::Name,
    });
    let mut hover = |hit| {
        let at = find_hit(&mut host, hit).unwrap_or_else(|| panic!("{hit:?} is on the page"));
        assert!(host.update_agent_settings_hover(at.x, at.y), "{hit:?}");
        host.editor_state().editor_ui.agent_settings.clone()
    };

    let over = hover(AgentSettingsHit::ToggleGenConfigEditor(0));
    assert_eq!(over.hover_image_gen_profile_header, Some(0));
    let over = hover(AgentSettingsHit::RemoveGenConfig(0));
    assert_eq!(over.hover_image_gen_profile_remove, Some(0));
    let over = hover(AgentSettingsHit::ToggleGenProviderMenu(0));
    assert_eq!(over.hover_image_gen_profile_provider, Some(0));
    let over = hover(AgentSettingsHit::TestGenConfig(0));
    assert_eq!(over.hover_image_gen_profile_test, Some(0));

    let panel = AgentSettingsPanel::for_editor(host.editor_state());
    let close = close_button_rect(panel.rect(VIEWPORT_W, VIEWPORT_H));
    assert!(host.update_agent_settings_hover(close.origin.x + 8.0, close.origin.y + 8.0));
    let settings = &mut host.editor_state_mut().editor_ui.agent_settings;
    assert!(settings.hover_agent_settings_close);
    settings.image_gen_provider_menu_open = Some(0);
    let (index, provider) = (0, ImageGenProvider::Gemini);
    let option = AgentSettingsHit::SelectGenProvider { index, provider };
    let at = find_hit(&mut host, option).expect("the open list shows Gemini");
    assert!(host.update_agent_settings_hover(at.x, at.y));
    let settings = &host.editor_state().editor_ui.agent_settings;
    let hovered = settings.hover_image_gen_provider_option;
    assert_eq!(hovered, Some((index, provider)));
}
