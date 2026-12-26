//! Why a server could not be used. The text goes to the model; the settings
//! page shows [`AgentMcpFailure`]. Neither carries a configured value or
//! what the server sent.

use std::fmt;

use de_editor_core::agent_mcp_servers::AgentMcpFailure;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpClientError {
    /// The program could not be started.
    Start {
        command: String,
    },
    /// The process ended or closed its output.
    Stopped,
    Timeout,
    Unreachable,
    /// An HTTP status other than success.
    Status(u16),
    /// The endpoint forgot the session; a new one may work.
    SessionLost,
    /// Not JSON-RPC, or longer than allowed.
    Protocol,
    /// The server answered with a JSON-RPC error.
    Rpc {
        code: i64,
    },
    /// Too many calls wait for this server.
    Busy,
    /// The turn that made the call was stopped.
    Cancelled,
}

impl McpClientError {
    pub(super) fn failure(&self) -> AgentMcpFailure {
        match self {
            Self::Start { command } => AgentMcpFailure::Start {
                command: command.clone(),
            },
            Self::Stopped | Self::Cancelled => AgentMcpFailure::Stopped,
            Self::Timeout | Self::Busy => AgentMcpFailure::Timeout,
            Self::Unreachable => AgentMcpFailure::Unreachable,
            Self::Status(status @ (401 | 403)) => AgentMcpFailure::Refused { status: *status },
            Self::Status(404) => AgentMcpFailure::Unreachable,
            Self::Status(_) | Self::SessionLost | Self::Protocol | Self::Rpc { .. } => {
                AgentMcpFailure::Protocol
            }
        }
    }
}

impl fmt::Display for McpClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Start { command } => write!(f, "could not start {command}"),
            Self::Stopped => f.write_str("the MCP server is not running"),
            Self::Timeout => f.write_str("the MCP server did not answer in time"),
            Self::Unreachable => f.write_str("the MCP server could not be reached"),
            Self::Status(status) => write!(f, "the MCP server answered HTTP {status}"),
            Self::SessionLost => f.write_str("the MCP server ended the session"),
            Self::Protocol => f.write_str("the MCP server's answer was not valid"),
            Self::Rpc { code } => write!(f, "the MCP server refused the call (code {code})"),
            Self::Busy => f.write_str("the MCP server is busy"),
            Self::Cancelled => f.write_str("the turn was stopped"),
        }
    }
}

impl std::error::Error for McpClientError {}
