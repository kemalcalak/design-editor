//! The one task that owns a server's connection: connect, publish the tools,
//! answer calls one at a time, close.

use std::sync::{Arc, Mutex, PoisonError};

use de_editor_core::agent_mcp_servers::{AgentMcpStatus, AgentMcpTransport};
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

use super::error::McpClientError;
use super::http::HttpTransport;
use super::limits;
use super::protocol::{handshake, ServerTool, Transport};
use super::stdio::StdioTransport;

/// Called, from any thread, when a server's status changed.
pub(super) type Wake = Arc<dyn Fn() + Send + Sync>;

pub(super) type CallAnswer = Result<Value, McpClientError>;

/// One tool call on its way to the task.
pub(super) struct Call {
    pub tool: String,
    pub arguments: Value,
    pub answer: std::sync::mpsc::SyncSender<CallAnswer>,
}

/// What the task last published.
#[derive(Clone)]
pub(super) struct ServerState {
    pub status: AgentMcpStatus,
    pub tools: Arc<Vec<ServerTool>>,
}

pub(super) struct Shared {
    state: Mutex<ServerState>,
    wake: Wake,
}

impl Shared {
    pub(super) fn new(wake: Wake) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(ServerState {
                status: AgentMcpStatus::Connecting,
                tools: Arc::default(),
            }),
            wake,
        })
    }

    pub(super) fn state(&self) -> ServerState {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn publish(&self, status: AgentMcpStatus, tools: Vec<ServerTool>) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = ServerState {
            status,
            tools: Arc::new(tools),
        };
        (self.wake)();
    }

    fn fail(&self, error: &McpClientError) {
        self.publish(AgentMcpStatus::Failed(error.failure()), Vec::new());
    }
}

type Connected = (Box<dyn Transport>, Vec<ServerTool>);

async fn connect(config: &AgentMcpTransport) -> Result<Connected, McpClientError> {
    let mut transport: Box<dyn Transport> = match config {
        AgentMcpTransport::Stdio { command, args, env } => {
            Box::new(StdioTransport::start(command, args, env)?)
        }
        AgentMcpTransport::Http { url, headers } => Box::new(HttpTransport::new(url, headers)?),
    };
    let tools = timeout(limits::CONNECT, handshake(transport.as_mut()))
        .await
        .unwrap_or(Err(McpClientError::Timeout));
    match tools {
        Ok(tools) => Ok((transport, tools)),
        Err(error) => {
            transport.close().await;
            Err(error)
        }
    }
}

async fn call(transport: &mut dyn Transport, call: &Call) -> CallAnswer {
    let params = serde_json::json!({ "name": call.tool, "arguments": call.arguments });
    timeout(limits::CALL, transport.request("tools/call", params))
        .await
        .unwrap_or(Err(McpClientError::Timeout))
}

/// Run the server until `stop` changes (or its sender goes).
pub(super) async fn run(
    config: AgentMcpTransport,
    shared: Arc<Shared>,
    mut calls: mpsc::Receiver<Call>,
    mut stop: watch::Receiver<bool>,
) {
    let connected = tokio::select! {
        biased;
        _ = stop.changed() => return,
        connected = connect(&config) => connected,
    };
    let (mut transport, tools) = match connected {
        Ok(connected) => connected,
        Err(error) => return shared.fail(&error),
    };
    shared.publish(ready(&tools), tools);

    loop {
        let next = tokio::select! {
            biased;
            _ = stop.changed() => break,
            next = calls.recv() => next,
            () = transport.closed() => {
                shared.fail(&McpClientError::Stopped);
                break;
            }
        };
        let Some(next) = next else { break };
        let mut answer = tokio::select! {
            biased;
            _ = stop.changed() => break,
            answer = call(transport.as_mut(), &next) => answer,
        };
        // The endpoint restarted: the call was not run, so a new session may
        // take it.
        if answer == Err(McpClientError::SessionLost) {
            let again = tokio::select! {
                biased;
                _ = stop.changed() => break,
                again = connect(&config) => again,
            };
            match again {
                Ok((fresh, tools)) => {
                    transport = fresh;
                    shared.publish(ready(&tools), tools);
                    answer = tokio::select! {
                        biased;
                        _ = stop.changed() => break,
                        answer = call(transport.as_mut(), &next) => answer,
                    };
                }
                Err(error) => {
                    shared.fail(&error);
                    let _ = next.answer.send(Err(error));
                    return;
                }
            }
        }
        let dead = matches!(
            answer,
            Err(McpClientError::Stopped | McpClientError::Protocol)
        );
        if let (true, Err(error)) = (dead, &answer) {
            shared.fail(error);
        }
        let _ = next.answer.send(answer);
        if dead {
            break;
        }
    }
    transport.close().await;
}

fn ready(tools: &[ServerTool]) -> AgentMcpStatus {
    AgentMcpStatus::Ready { tools: tools.len() }
}
