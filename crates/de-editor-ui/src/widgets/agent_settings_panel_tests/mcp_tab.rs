//! The MCP page's own server: its switch, endpoint and port.

use super::*;

fn mcp(running: bool, density: ChromeDensity) -> EditorState {
    let mut state = state_on(AgentSettingsTab::Mcp, density);
    state.editor_ui.agent_settings.mcp_server.running = running;
    state
}

#[test]
fn the_switch_starts_and_stops_the_server() {
    for density in ChromeDensity::ALL {
        let mut state = mcp(false, density);
        press(&mut state, AgentSettingsHit::ToggleMcpServer);
        assert!(state.editor_ui.agent_settings.mcp_server.running);
        assert!(painted(&state, 0).1.text_at("Running").is_some());
        press(&mut state, AgentSettingsHit::ToggleMcpServer);
        assert!(!state.editor_ui.agent_settings.mcp_server.running);
    }
}

#[test]
fn the_endpoint_copies_and_says_so_for_a_while() {
    for density in ChromeDensity::ALL {
        let mut state = mcp(true, density);
        let at = reach(&mut state, AgentSettingsHit::CopyMcpClientConfig).expect("a copy button");
        let shows = |state: &EditorState, now, icon: Icon| {
            let paths = icon.paths();
            let (_, backend) = painted(state, now);
            backend.icons.iter().any(|(path, spot, _)| {
                paths.contains(&path.as_str())
                    && (spot.x - at.x).abs() < 28.0
                    && (spot.y - at.y).abs() < 28.0
            })
        };
        assert!(shows(&state, 0, Icon::Copy) && !shows(&state, 0, Icon::Check));
        let settings: &mut AgentSettings = &mut state.editor_ui.agent_settings;
        settings.mcp_client_config_copied_at_ms = Some(1_000);
        assert!(shows(&state, 1_500, Icon::Check) && !shows(&state, 1_500, Icon::Copy));
        assert!(shows(&state, 3_100, Icon::Copy));
    }
}

#[test]
fn the_port_is_editable_only_while_the_server_is_stopped() {
    for density in ChromeDensity::ALL {
        let port = AgentSettingsHit::FocusMcpPort;
        assert_eq!(reach(&mut mcp(true, density), port), None);
        let mut state = mcp(false, density);
        press(&mut state, port);
        assert_eq!(
            state.editor_ui.agent_settings.focus,
            Some(SettingsFocus::McpPort)
        );
        let ink = AgentSettingsPanel::for_editor(&state).theme.foreground;
        assert_eq!(painted(&state, 100).1.carets(ink).len(), 1);
        assert!(painted(&state, 500).1.carets(ink).is_empty());
    }
}
