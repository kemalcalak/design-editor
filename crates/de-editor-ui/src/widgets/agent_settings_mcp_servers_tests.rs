use std::collections::BTreeMap;

use super::*;
use crate::widgets::agent_settings_panel::AgentSettingsPanel;
use crate::widgets::label_fit_test_support::fresh_backend;
use crate::widgets::test_family_gap_backend::FamilyGapBackend;
use crate::widgets::Widget;
use de_editor_core::agent_mcp_servers::AgentMcpFailure;
use de_editor_core::agent_settings::AgentSettingsTab;
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::EditorState;

fn state(density: ChromeDensity) -> EditorState {
    let mut state = EditorState::default();
    let ui = &mut state.editor_ui;
    ui.locale = Locale::EnUs;
    ui.chrome_density = density;
    ui.agent_settings.tab = AgentSettingsTab::Mcp;
    state
}

fn with_presets(density: ChromeDensity) -> EditorState {
    let mut state = state(density);
    for preset in AgentMcpPreset::ALL {
        state.editor_ui.agent_settings.add_agent_mcp_preset(preset);
    }
    state
}

/// The page scrolled to its end, painted.
fn painted(state: &mut EditorState, viewport: (f32, f32)) -> (Rect, FamilyGapBackend) {
    let mut backend = fresh_backend();
    state.editor_ui.agent_settings.scroll_y.offset = 1.0e6;
    let panel = AgentSettingsPanel::for_editor(state);
    let rect = panel.rect(viewport.0, viewport.1);
    let mut cx = PaintCx {
        backend: &mut backend,
    };
    panel.paint(&mut cx, rect);
    (rect, backend)
}

fn paints(backend: &FamilyGapBackend, text: &str) -> bool {
    backend.runs.iter().any(|run| run.text == text)
}

#[test]
fn each_server_shows_its_state() {
    for density in ChromeDensity::ALL {
        let mut state = with_presets(density);
        let settings = &mut state.editor_ui.agent_settings;
        let at = |settings: &AgentSettings, name: &str| {
            let mut servers = settings.agent_mcp_servers.iter();
            servers.position(|server| server.name == name).unwrap()
        };
        let (context7, playwright) = (at(settings, "Context7"), at(settings, "Playwright"));
        settings.toggle_agent_mcp_server(context7);
        settings.toggle_agent_mcp_server(playwright);
        let failure = AgentMcpFailure::Start {
            command: "npx".into(),
        };
        settings.agent_mcp_ui.status = BTreeMap::from([
            (
                "Context7".to_string(),
                AgentMcpStatus::Ready {
                    tools: 12,
                    left_out: 0,
                },
            ),
            ("Playwright".to_string(), AgentMcpStatus::Failed(failure)),
        ]);
        let (_, backend) = painted(&mut state, (1200.0, 800.0));
        for text in [
            "Context7",
            "12 tools",
            "Playwright",
            "Could not start “npx”",
            "GitHub",
            "Not set up",
        ] {
            assert!(paints(&backend, text), "{density:?} {text}");
        }
        // A server that is off has no state, whatever it last had.
        let settings = &mut state.editor_ui.agent_settings;
        settings.toggle_agent_mcp_server(context7);
        assert!(!paints(&painted(&mut state, (1200.0, 800.0)).1, "12 tools"));
    }
}

#[test]
fn every_control_answers_on_its_own_row() {
    for density in ChromeDensity::ALL {
        let mut state = with_presets(density);
        let (rect, _) = painted(&mut state, (1200.0, 800.0));
        let panel = AgentSettingsPanel::for_editor(&state);
        let mut last = 0.0;
        for index in 0..3 {
            use crate::widgets::agent_settings_panel::AgentSettingsHit::AgentMcp;
            let toggle = panel.point_for_hit(rect, AgentMcp(AgentMcpAction::Toggle(index)));
            let remove = panel.point_for_hit(rect, AgentMcp(AgentMcpAction::Remove(index)));
            let (toggle, remove) = (toggle.expect("a switch"), remove.expect("a bin"));
            assert!(remove.x < toggle.x && (remove.y - toggle.y).abs() < 20.0);
            assert!(toggle.y > last, "below the row before");
            last = toggle.y;
        }
    }
}

#[test]
fn an_empty_list_says_what_it_is_for() {
    let mut state = state(ChromeDensity::Compact);
    let text = de_i18n::translate(Locale::EnUs, "settings.mcp.noServers");
    assert!(paints(&painted(&mut state, (1200.0, 800.0)).1, text));
}

/// The menu offers what is not in the list, whole inside the window even
/// when that is short.
#[test]
fn the_add_menu_offers_what_is_missing_inside_the_window() {
    for viewport in [(1200.0, 800.0), (700.0, 420.0)] {
        for density in ChromeDensity::ALL {
            let mut state = state(density);
            let settings = &mut state.editor_ui.agent_settings;
            settings.add_agent_mcp_preset(AgentMcpPreset::GitHub);
            settings.agent_mcp_ui.add_menu_open = true;
            let (rect, _) = painted(&mut state, viewport);
            let _scope = crate::widgets::chrome_density::enter(density);
            let panel = AgentSettingsPanel::for_editor(&state);
            let content = panel.resolved_content_viewport(rect);
            let scroll = panel.effective_scroll(rect);
            let ui = &state.editor_ui;
            let menu = menu_rect(ui, rect, content, scroll, &mut LabelWidths::cached());
            assert!(menu.origin.y >= rect.origin.y);
            assert!(menu.origin.y + menu.size.y <= rect.origin.y + rect.size.y);
            let offered = [
                AgentMcpAction::AddPreset(AgentMcpPreset::Context7),
                AgentMcpAction::AddPreset(AgentMcpPreset::Playwright),
                AgentMcpAction::AddCustom,
            ];
            assert_eq!(menu_actions(&ui.agent_settings), offered);
            for (index, action) in offered.into_iter().enumerate() {
                let row = menu_row(menu, index);
                let point = Point2D::new(row.origin.x + 20.0, row.origin.y + 15.0);
                assert_eq!(
                    add_menu_hit(ui, rect, content, scroll, point),
                    AddMenuHit::Action(action)
                );
            }
        }
    }
}

/// The title's two buttons fit beside it in every locale.
#[test]
fn the_title_and_its_buttons_share_a_narrow_row_in_every_locale() {
    let mut backend = fresh_backend();
    for (locale, width) in Locale::ALL
        .into_iter()
        .flat_map(|locale| [350.0, 440.0, 640.0].map(|width| (locale, width)))
    {
        let title = Rect::xywh(0.0, 0.0, width, 24.0);
        let painted = title_buttons(title, &mut LabelWidths::measuring(&mut backend), locale);
        let pressed = title_buttons(title, &mut LabelWidths::cached(), locale);
        assert_eq!(painted, pressed, "{locale:?}");
        assert!(painted[0].origin.x >= 220.0, "{locale:?}: {painted:?}");
    }
}

/// An embedded editor's agent belongs to its host.
#[test]
fn a_managed_editor_has_no_servers_of_its_own() {
    let mut settings = with_presets(ChromeDensity::Compact)
        .editor_ui
        .agent_settings
        .clone();
    let content = Rect::xywh(0.0, 0.0, 600.0, 600.0);
    let title = title_rect(content, &settings);
    let [edit, _] = title_buttons(title, &mut LabelWidths::cached(), Locale::EnUs);
    let point = Point2D::new(edit.origin.x + 5.0, edit.origin.y + 5.0);
    let hit = |settings: &AgentSettings| hit_test(content, settings, Locale::EnUs, point);
    assert_eq!(hit(&settings), Some(AgentMcpAction::EditJson));
    settings.embed_mcp_url = Some("http://127.0.0.1:1/mcp".into());
    assert_eq!(hit(&settings), None);
}
