//! Every plain button of the window washes under the pointer and more
//! strongly under a press, on the spot that answers it.

use super::*;
use de_editor_core::agent_mcp_servers::{AgentMcpAction, AgentMcpPreset};

type Hover = fn(&mut AgentSettings);

fn wash_at(state: &EditorState, at: Point2D) -> Option<Color> {
    let theme = AgentSettingsPanel::for_editor(state).theme;
    let pressed = theme.button_hover.with_alpha(theme.button_hover.a * 1.8);
    let (_, backend) = painted(state, 0);
    let mut washes = backend.round_fills.iter().filter(|(rect, color)| {
        rect.contains(at) && (*color == theme.button_hover || *color == pressed)
    });
    washes.next().map(|(_, color)| *color)
}

fn check(mut state: EditorState, hit: AgentSettingsHit, button: AgentSettingsButton, hover: Hover) {
    let mut at = reach(&mut state, hit).unwrap_or_else(|| panic!("{hit:?} is on the page"));
    // Off the target's very edge: a wash may keep a little clear of it.
    for (dx, dy) in [(6.0, 0.0), (0.0, 6.0)] {
        let inner = Point2D::new(at.x + dx, at.y + dy);
        if hit_at(&state, inner) == hit {
            at = inner;
        }
    }
    assert_eq!(wash_at(&state, at), None, "{hit:?} at rest");
    let hovered = AgentSettingsPanel::for_editor(&state).theme.button_hover;
    let mut over = state.clone();
    hover(&mut over.editor_ui.agent_settings);
    assert_eq!(wash_at(&over, at), Some(hovered), "{hit:?} hovered");
    state.editor_ui.pressed_button = Some(ButtonPressTarget::AgentSettings(button));
    let pressed = hovered.with_alpha(hovered.a * 1.8);
    assert_eq!(wash_at(&state, at), Some(pressed), "{hit:?} pressed");
}

#[test]
fn the_images_page() {
    use AgentSettingsButton as Button;
    use AgentSettingsHit as Hit;
    for density in ChromeDensity::ALL {
        let mut state = state_on(AgentSettingsTab::Images, density);
        let settings = &mut state.editor_ui.agent_settings;
        settings.images_advanced_open = true;
        settings.openverse_client_id = "client".into();
        settings.add_image_gen_profile();
        settings.image_gen_profiles[0].api_key = "sk-test".into();
        settings.focus = Some(SettingsFocus::ImageGenProfile {
            index: 0,
            field: ImageGenField::Name,
        });
        let cases: [(Hit, Button, Hover); 6] = [
            (Hit::TestImageSearch, Button::ImageSearchTest, |s| {
                s.hover_image_search_test_button = true;
            }),
            (Hit::AddGenConfig, Button::ImageGenAdd, |s| {
                s.hover_image_gen_add_button = true;
            }),
            (
                Hit::ToggleGenConfigEditor(0),
                Button::ImageProfileHeader(0),
                |s| {
                    s.hover_image_gen_profile_header = Some(0);
                },
            ),
            (
                Hit::RemoveGenConfig(0),
                Button::ImageProfileRemove(0),
                |s| {
                    s.hover_image_gen_profile_remove = Some(0);
                },
            ),
            (
                Hit::ToggleGenProviderMenu(0),
                Button::ImageProfileProvider(0),
                |s| {
                    s.hover_image_gen_profile_provider = Some(0);
                },
            ),
            (Hit::TestGenConfig(0), Button::ImageProfileTest(0), |s| {
                s.hover_image_gen_profile_test = Some(0);
            }),
        ];
        for (hit, button, hover) in cases {
            check(state.clone(), hit, button, hover);
        }
        state.editor_ui.agent_settings.image_gen_provider_menu_open = Some(0);
        let (index, provider) = (0, ImageGenProvider::Replicate);
        check(
            state,
            Hit::SelectGenProvider { index, provider },
            Button::ImageProviderOption { index, provider },
            |s| s.hover_image_gen_provider_option = Some((0, ImageGenProvider::Replicate)),
        );
    }
}

#[test]
fn the_mcp_and_general_pages() {
    use AgentSettingsButton as Button;
    for density in ChromeDensity::ALL {
        let mut state = state_on(AgentSettingsTab::Mcp, density);
        state
            .editor_ui
            .agent_settings
            .add_agent_mcp_preset(AgentMcpPreset::Playwright);
        check(
            state.clone(),
            AgentSettingsHit::CopyMcpClientConfig,
            Button::McpClientConfigCopy,
            |s| s.hover_mcp_client_config_copy = true,
        );
        let cases: [(AgentMcpAction, Hover); 3] = [
            (AgentMcpAction::EditJson, |s| {
                s.hover_button = Some(Button::AgentMcp(AgentMcpAction::EditJson));
            }),
            (AgentMcpAction::ToggleAddMenu, |s| {
                s.hover_button = Some(Button::AgentMcp(AgentMcpAction::ToggleAddMenu));
            }),
            (AgentMcpAction::Remove(0), |s| {
                s.hover_button = Some(Button::AgentMcp(AgentMcpAction::Remove(0)));
            }),
        ];
        for (action, hover) in cases {
            check(
                state.clone(),
                AgentSettingsHit::AgentMcp(action),
                Button::AgentMcp(action),
                hover,
            );
        }
        state.editor_ui.agent_settings.agent_mcp_ui.add_menu_open = true;
        check(
            state,
            AgentSettingsHit::AgentMcp(AgentMcpAction::AddCustom),
            Button::AgentMcp(AgentMcpAction::AddCustom),
            |s| s.hover_button = Some(Button::AgentMcp(AgentMcpAction::AddCustom)),
        );
        check(
            state_on(AgentSettingsTab::General, density),
            AgentSettingsHit::CheckUpdatesButton,
            Button::Update,
            |s| s.hover_button = Some(Button::Update),
        );
    }
}

#[test]
fn a_switch_takes_the_accent_only_while_it_is_on() {
    let theme = crate::theme::Theme::light();
    let track = |on: bool| {
        let mut backend = CaptureBackend::default();
        let mut cx = PaintCx {
            backend: &mut backend,
        };
        let rect = Rect::xywh(10.0, 10.0, 32.0, 18.0);
        crate::widgets::agent_settings_switch::paint_settings_switch(&mut cx, &theme, rect, on);
        backend.round_fills.first().expect("a track").1
    };
    assert_eq!(track(true), theme.primary);
    assert_ne!(track(false), theme.primary);
}
