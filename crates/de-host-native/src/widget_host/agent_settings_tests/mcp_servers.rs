//! The built-in agent's servers through the host: adding, switching,
//! removing, and their JSON, over the editor and over Home.

use super::*;
use de_editor_core::agent_mcp_servers::{AgentMcpAction, AgentMcpPreset, AgentMcpServer};
use de_editor_ui::widgets::shader_source_editor::centred_layout;

fn act(host: &mut WidgetHostNative, action: AgentMcpAction) {
    click(host, AgentSettingsHit::AgentMcp(action));
}

fn servers(host: &WidgetHostNative) -> &[AgentMcpServer] {
    &host
        .editor_state()
        .editor_ui
        .agent_settings
        .agent_mcp_servers
}

#[test]
fn a_server_is_added_off_switched_on_and_removed() {
    each_surface(AgentSettingsTab::Mcp, |host| {
        act(host, AgentMcpAction::ToggleAddMenu);
        act(host, AgentMcpAction::AddPreset(AgentMcpPreset::Context7));
        assert_eq!(servers(host).len(), 1);
        assert!(!servers(host)[0].enabled, "off until the user says so");
        act(host, AgentMcpAction::Toggle(0));
        assert!(servers(host)[0].enabled);
        act(host, AgentMcpAction::Remove(0));
        assert!(servers(host).is_empty());
    });
}

#[test]
fn escape_and_an_outside_press_close_the_menu_first() {
    each_surface(AgentSettingsTab::Mcp, |host| {
        let open = |host: &WidgetHostNative| {
            let settings = &host.editor_state().editor_ui.agent_settings;
            settings.agent_mcp_ui.add_menu_open
        };
        act(host, AgentMcpAction::ToggleAddMenu);
        assert!(open(host) && host.apply_escape());
        assert!(!open(host) && host.editor_state().editor_ui.agent_settings_open);
        act(host, AgentMcpAction::ToggleAddMenu);
        host.apply_press(2.0, 2.0, VIEWPORT_W, VIEWPORT_H);
        host.apply_release_with_viewport(VIEWPORT_W, VIEWPORT_H);
        assert!(!open(host));
    });
}

#[test]
fn the_json_takes_typing_the_wheel_and_apply() {
    each_surface(AgentSettingsTab::Mcp, |host| {
        act(host, AgentMcpAction::EditJson);
        assert!(host.editor_state().editor_ui.editing_mcp_servers());
        assert!(host.shader_source_editor_focused());
        let undo = host.editor_state().history.past.len();
        let layout = centred_layout(VIEWPORT_W, VIEWPORT_H);
        let inside =
            |rect: de_editor_ui::Rect| Point2D::new(rect.origin.x + 4.0, rect.origin.y + 4.0);

        // A press beside it does nothing to the page under it.
        click_at(host, Point2D::new(2.0, 2.0));
        assert!(host.editor_state().editor_ui.editing_mcp_servers());
        assert!(host.editor_state().editor_ui.agent_settings_open);

        let state = host.editor_state_mut();
        de_editor_core::shader_source_editor::select_all(state, 0);
        type_text(host, r#"{"mcpServers": {"files": {"command": "npx"}}"#);
        click_at(host, inside(layout.apply));
        assert!(servers(host).is_empty(), "one brace short");
        assert!(host.editor_state().editor_ui.editing_mcp_servers());
        type_text(host, "}");
        click_at(host, inside(layout.apply));
        assert_eq!(servers(host).len(), 1);
        assert_eq!(servers(host)[0].name, "files");
        assert!(!host.editor_state().editor_ui.editing_mcp_servers());
        assert_eq!(host.editor_state().history.past.len(), undo);

        // The wheel over it is its own; Escape closes only it.
        act(host, AgentMcpAction::EditJson);
        let page = &host.editor_state().editor_ui.agent_settings;
        let offset = page.scroll_y.offset;
        let at = inside(layout.code);
        assert!(host.apply_wheel(at.x, at.y, 40.0, VIEWPORT_W, VIEWPORT_H));
        let page = &host.editor_state().editor_ui.agent_settings;
        assert_eq!(page.scroll_y.offset, offset);
        assert!(host.apply_escape());
        assert!(!host.editor_state().editor_ui.editing_mcp_servers());
        assert!(host.editor_state().editor_ui.agent_settings_open);
    });
}
