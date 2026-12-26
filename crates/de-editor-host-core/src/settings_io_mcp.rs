//! The built-in agent's MCP servers in `settings.json` (#402). The file is
//! private to the user (mode 0600) and holds the API keys already; the env
//! and header values are kept nowhere else.

use std::collections::BTreeMap;

use de_editor_core::agent_mcp_servers::{AgentMcpServer, AgentMcpTransport, MAX_SERVERS};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub(super) struct AgentMcpServerPayload {
    name: String,
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    args: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    env: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    headers: BTreeMap<String, String>,
}

impl std::fmt::Debug for AgentMcpServerPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentMcpServerPayload")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

pub(super) fn to_payload(servers: &[AgentMcpServer]) -> Vec<AgentMcpServerPayload> {
    servers
        .iter()
        .map(|server| {
            let base = AgentMcpServerPayload {
                name: server.name.clone(),
                enabled: server.enabled,
                ..Default::default()
            };
            match server.transport.clone() {
                AgentMcpTransport::Stdio { command, args, env } => AgentMcpServerPayload {
                    command: Some(command),
                    args,
                    env,
                    ..base
                },
                AgentMcpTransport::Http { url, headers } => AgentMcpServerPayload {
                    url: Some(url),
                    headers,
                    ..base
                },
            }
        })
        .collect()
}

/// Entries this build understands, each name once.
pub(super) fn from_payload(servers: Vec<AgentMcpServerPayload>) -> Vec<AgentMcpServer> {
    let mut out: Vec<AgentMcpServer> = Vec::new();
    for server in servers {
        let transport = match (server.command, server.url) {
            (Some(command), None) => AgentMcpTransport::Stdio {
                command,
                args: server.args,
                env: server.env,
            },
            (None, Some(url)) => AgentMcpTransport::Http {
                url,
                headers: server.headers,
            },
            _ => continue,
        };
        let known = out.iter().any(|kept| kept.name == server.name);
        if known || server.name.is_empty() || out.len() >= MAX_SERVERS {
            continue;
        }
        out.push(AgentMcpServer {
            name: server.name,
            enabled: server.enabled,
            transport,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use de_editor_core::agent_mcp_servers::parse_servers;

    #[test]
    fn servers_survive_a_save_and_a_load_with_their_switch() {
        let text = r#"{"mcpServers": {
            "local": {"command": "npx", "args": ["-y", "x"], "env": {"KEY": "v"}},
            "remote": {"url": "https://example.test/mcp", "headers": {"A": "b"}}
        }}"#;
        let mut servers = parse_servers(text, &[]).unwrap();
        servers[1].enabled = true;
        let payload = to_payload(&servers);
        assert!(!format!("{payload:?}").contains("\"v\""));
        let json = serde_json::to_string(&payload).unwrap();
        let read: Vec<AgentMcpServerPayload> = serde_json::from_str(&json).unwrap();
        assert_eq!(from_payload(read), servers);
    }
}
