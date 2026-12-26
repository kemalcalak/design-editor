use de_editor_core::agent_mcp_servers::{
    AgentMcpFailure, AgentMcpServer, AgentMcpStatus, AgentMcpTransport,
};

use super::*;

/// The page shows how a server is once it is on, and nothing once it is off.
#[test]
fn the_settings_start_stop_and_show_a_server() {
    let mut app = DesktopApp::new(None);
    app.host
        .editor_state_mut()
        .editor_ui
        .agent_settings
        .agent_mcp_servers = vec![AgentMcpServer {
        name: "files".into(),
        enabled: false,
        transport: AgentMcpTransport::Stdio {
            command: "no-such-program-402".into(),
            args: Vec::new(),
            env: Default::default(),
        },
    }];
    let status = |app: &DesktopApp| {
        let page = &app
            .host
            .editor_state()
            .editor_ui
            .agent_settings
            .agent_mcp_ui;
        page.status.get("files").cloned()
    };
    let turn = |app: &mut DesktopApp, on| {
        let settings = &mut app.host.editor_state_mut().editor_ui.agent_settings;
        settings.agent_mcp_servers[0].enabled = on;
        app.reconcile_agent_mcp()
    };
    assert!(!turn(&mut app, false));
    assert!(
        SERVERS.with_borrow(|state| matches!(state, Servers::Unused)),
        "nothing is set up"
    );

    assert!(turn(&mut app, true));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while status(&app) == Some(AgentMcpStatus::Connecting) {
        assert!(std::time::Instant::now() < end);
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.reconcile_agent_mcp();
    }
    let failure = AgentMcpFailure::Start {
        command: "no-such-program-402".into(),
    };
    assert_eq!(status(&app), Some(AgentMcpStatus::Failed(failure)));
    assert!(tools().is_empty());

    turn_started();
    app.reconcile_agent_mcp();
    assert_eq!(
        status(&app),
        Some(AgentMcpStatus::Connecting),
        "tried again"
    );

    assert!(turn(&mut app, false));
    assert_eq!(status(&app), None);

    // "Restart to update" closes the servers with events still to come.
    turn(&mut app, true);
    shutdown();
    app.reconcile_agent_mcp();
    assert!(SERVERS.with_borrow(|state| matches!(state, Servers::Left)));
}
