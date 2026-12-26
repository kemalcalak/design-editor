//! The built-in agent's MCP servers in the running app (#402): they follow
//! the settings after every event, their state shows on the MCP page, and a
//! chat turn takes the tools of the ones that are ready. The client is
//! `de_host_services::agent_mcp`.
//!
//! The runtime lives on the UI thread, the only one that starts, stops or
//! asks it for tools.

use std::cell::RefCell;

use de_host_services::agent_mcp::{AgentMcpRuntime, AgentMcpTools};

use crate::DesktopApp;

/// The servers over the app's life.
enum Servers {
    /// None was ever on.
    Unused,
    Running(AgentMcpRuntime),
    /// The app is leaving: events may still come, nothing starts any more.
    Left,
}

impl Servers {
    fn running(&mut self) -> Option<&mut AgentMcpRuntime> {
        match self {
            Self::Running(runtime) => Some(runtime),
            Self::Unused | Self::Left => None,
        }
    }
}

thread_local! {
    static SERVERS: RefCell<Servers> = const { RefCell::new(Servers::Unused) };
}

impl DesktopApp {
    /// Start and stop servers as the settings say, and show how they are.
    /// `true` when a shown state changed. Never waits for a server.
    pub(crate) fn reconcile_agent_mcp(&mut self) -> bool {
        let servers = &self
            .host
            .editor_state()
            .editor_ui
            .agent_settings
            .agent_mcp_servers;
        let statuses = SERVERS.with_borrow_mut(|state| {
            if matches!(state, Servers::Unused) && servers.iter().any(|server| server.enabled) {
                *state = Servers::Running(AgentMcpRuntime::new(self.mcp_wake_callback()));
            }
            let runtime = state.running()?;
            runtime.reconcile(servers);
            Some(runtime.statuses())
        });
        let Some(statuses) = statuses else {
            return false;
        };
        let page = &self
            .host
            .editor_state()
            .editor_ui
            .agent_settings
            .agent_mcp_ui;
        if page.status == statuses {
            return false;
        }
        self.host
            .editor_state_mut()
            .editor_ui
            .agent_settings
            .agent_mcp_ui
            .status = statuses;
        self.host.mark_editor_state_dirty();
        true
    }
}

/// The tools of the servers that are ready now.
pub(crate) fn tools() -> AgentMcpTools {
    SERVERS.with_borrow_mut(|state| {
        state
            .running()
            .map(|runtime| runtime.tools())
            .unwrap_or_default()
    })
}

/// A turn of the built-in agent begins: give the servers that failed one more
/// try. Not called for the sub-agents a turn starts.
pub(crate) fn turn_started() {
    SERVERS.with_borrow_mut(|state| {
        if let Some(runtime) = state.running() {
            runtime.retry_failed();
        }
    });
}

/// Close every server; the app is leaving.
pub(crate) fn shutdown() {
    if let Servers::Running(mut runtime) = SERVERS.replace(Servers::Left) {
        runtime.shutdown();
    }
}

#[cfg(test)]
#[path = "agent_mcp_host_tests.rs"]
mod tests;
