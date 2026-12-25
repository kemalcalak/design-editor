use super::*;
use crate::widgets::label_widths::LabelWidths;
use de_editor_core::{BuiltinAgentConfig, BuiltinAgentKind, BuiltinAgentPresetKey};

fn ui() -> EditorUiState {
    EditorUiState {
        locale: de_editor_core::Locale::EnUs,
        ..EditorUiState::default()
    }
}

fn ready_agent() -> BuiltinAgentConfig {
    BuiltinAgentConfig {
        id: "anthropic".into(),
        preset: BuiltinAgentPresetKey::Anthropic,
        display_name: "Anthropic".into(),
        kind: BuiltinAgentKind::Anthropic,
        api_key: "sk-test".into(),
        models: vec!["claude".into()],
        base_url: "https://api.anthropic.com".into(),
        enabled: true,
    }
}

#[test]
fn nothing_live_reads_as_the_set_up_label() {
    let ui = ui();
    let actions = CanvasActions::for_editor_ui(&ui);
    assert!(!actions.status.live());
    assert_eq!(status_text(&ui, actions.status), "Agents & MCP");
}

#[test]
fn ready_builtin_agents_and_mcp_clis_both_count() {
    let mut ui = ui();
    ui.agent_settings.builtin_agents = vec![ready_agent(), ready_agent()];
    ui.agent_settings.mcp_cli_enabled[0] = true;
    let actions = CanvasActions::for_editor_ui(&ui);
    assert_eq!(actions.status, AgentStatus { agents: 2, mcp: 1 });
    assert_eq!(status_text(&ui, actions.status), "2 agents · 1 MCP");
    ui.agent_settings.builtin_agents.truncate(1);
    ui.agent_settings.mcp_cli_enabled[0] = false;
    assert_eq!(status_text(&ui, AgentStatus::for_editor_ui(&ui)), "1 agent");
}

#[test]
fn the_plug_opens_settings_and_leads_the_group() {
    let actions = CanvasActions::for_editor_ui(&ui());
    let layout = actions.layout_right(1400.0, 14.0, false, &mut LabelWidths::cached());
    let centre = |r: Rect| Point2D::new(r.origin.x + r.size.x / 2.0, r.origin.y + r.size.y / 2.0);
    assert_eq!(
        actions.hit_test(&layout, centre(layout.status)),
        Some(ChromeHit::OpenAgentSettings)
    );
    assert!(layout.status.origin.x + layout.status.size.x < layout.code.origin.x);
    assert_eq!(
        actions.hit_test(&layout, centre(layout.code)),
        Some(ChromeHit::ToggleCodeView)
    );
}

/// The pill covers the inspector's width with Export at its end, and gives
/// up only the spare room between them on a narrow canvas.
#[test]
fn the_pill_is_as_wide_as_the_inspector_until_it_has_to_be_tight() {
    use de_editor_core::chrome_metrics::ChromeDensity;
    for (density, width) in [
        (ChromeDensity::Compact, 232.0),
        (ChromeDensity::Comfortable, 272.0),
    ] {
        let mut ui = ui();
        ui.chrome_density = density;
        let actions = CanvasActions::for_editor_ui(&ui);
        let wide = actions.layout_right(1400.0, 12.0, false, &mut LabelWidths::cached());
        assert_eq!(wide.rect, Rect::xywh(1400.0 - width, 12.0, width, 36.0));
        let tight = actions.layout_right(1400.0, 12.0, true, &mut LabelWidths::cached());
        assert!(tight.rect.size.x < width);
        for layout in [wide, tight] {
            assert_eq!(layout.export.origin.x + layout.export.size.x, 1396.0);
            assert!(layout.export.origin.x >= layout.download.origin.x + BUTTON + GAP - 0.01);
        }
    }
}

#[test]
fn a_plug_press_opens_settings_through_the_shared_flow() {
    use crate::widgets::press_flow::{apply_shared_chrome_hit, ChromePress};
    let mut state = de_editor_core::EditorState::default();
    let press = apply_shared_chrome_hit(&mut state, ChromeHit::OpenAgentSettings, 1);
    assert_eq!(press, ChromePress::SettingsOpened);
    assert!(state.editor_ui.agent_settings_open);
}
