//! The one task that owns a server's connection: connect, publish the tools,
//! answer calls one at a time, close.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use de_editor_core::agent_mcp_servers::{AgentMcpStatus, AgentMcpTransport};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;

use super::error::McpClientError;
use super::http::HttpTransport;
use super::limits;
use super::protocol::{handshake, ServerTools, Transport};
use super::stdio::StdioTransport;

/// Called, from any thread, when a server's status changed.
pub(super) type Wake = Arc<dyn Fn() + Send + Sync>;

pub(super) type CallAnswer = Result<Value, McpClientError>;

/// Raised when a turn is stopped.
pub(super) type CancelFlag = Arc<AtomicBool>;

/// One tool call on its way to the task.
pub(super) struct Call {
    pub tool: String,
    pub arguments: Value,
    /// Closed when the turn no longer waits: the call is then not sent, or
    /// is called off.
    pub answer: oneshot::Sender<CallAnswer>,
    /// The turn's own flag. Its calls each notice it in their own time, so a
    /// queued one could otherwise start in between.
    pub cancel: Option<CancelFlag>,
}

impl Call {
    fn unwanted(&self) -> bool {
        let stopped = |flag: &CancelFlag| flag.load(Ordering::Acquire);
        self.answer.is_closed() || self.cancel.as_ref().is_some_and(stopped)
    }
}

/// What the task last published.
#[derive(Clone)]
pub(super) struct ServerState {
    pub status: AgentMcpStatus,
    pub tools: Arc<ServerTools>,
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

    fn publish(&self, status: AgentMcpStatus, tools: ServerTools) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = ServerState {
            status,
            tools: Arc::new(tools),
        };
        (self.wake)();
    }

    fn fail(&self, error: &McpClientError) {
        self.publish(
            AgentMcpStatus::Failed(error.failure()),
            ServerTools::default(),
        );
    }
}

type Connected = (Box<dyn Transport>, ServerTools);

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

/// Make the call. A call nobody waits for any more reads as `Cancelled`.
/// `Stopped`: the connection is of no more use.
async fn call(transport: &mut dyn Transport, call: &mut Call) -> CallAnswer {
    let params = serde_json::json!({ "name": call.tool, "arguments": call.arguments });
    if call.unwanted() {
        return Err(McpClientError::Cancelled);
    }
    let answer = tokio::select! {
        biased;
        () = call.answer.closed() => Err(McpClientError::Cancelled),
        answer = timeout(limits::CALL, transport.request("tools/call", params)) => {
            answer.unwrap_or(Err(McpClientError::Timeout))
        }
    };
    if matches!(
        answer,
        Err(McpClientError::Cancelled | McpClientError::Timeout)
    ) {
        // The server may still work on it. When it cannot even be told, its
        // stream may hold half a message.
        let told = timeout(limits::STOP_GRACE, transport.give_up()).await;
        if !matches!(told, Ok(Ok(()))) && !transport.answers_apart() {
            return Err(McpClientError::Stopped);
        }
    }
    answer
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
        let Some(mut next) = next else { break };
        let mut answer = tokio::select! {
            biased;
            _ = stop.changed() => break,
            answer = call(transport.as_mut(), &mut next) => answer,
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
                        answer = call(transport.as_mut(), &mut next) => answer,
                    };
                }
                Err(error) => {
                    shared.fail(&error);
                    let _ = next.answer.send(Err(error));
                    return;
                }
            }
        }
        let dead = match &answer {
            Err(McpClientError::Stopped) => true,
            // Over one stream, what follows cannot be trusted either.
            Err(McpClientError::Protocol) => !transport.answers_apart(),
            _ => false,
        };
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

fn ready(tools: &ServerTools) -> AgentMcpStatus {
    AgentMcpStatus::Ready {
        tools: tools.tools.len(),
        left_out: tools.left_out,
    }
}
