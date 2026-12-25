//! The servers' tools as a chat turn sees them.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use de_ai::chat_provider::{
    BlockerReport, ChatToolDef, ChatToolExecutor, ChatToolResult, FinalizeReport,
    UnfilledScreensReport,
};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::error::McpClientError;
use super::limits;
use super::protocol::ServerTool;
use super::supervisor::Call;

/// Reserved pseudo-tool: tells the host what an external call returned, so
/// its transcript card gets its result. The arguments are
/// `{"name", "content", "isError"}`.
pub const EXTERNAL_TOOL_RESULT_OP: &str = "__external_tool_result";

const PREFIX: &str = "mcp__";
const NAME_CHARS: usize = 64;

/// Whether `name` is a tool of one of the user's servers. The host answers
/// such a call with permission to run it, never by running it.
pub fn is_external_tool(name: &str) -> bool {
    name.starts_with(PREFIX)
}

pub(super) struct ReadyServer {
    pub name: String,
    pub tools: Arc<Vec<ServerTool>>,
    pub calls: mpsc::Sender<Call>,
}

struct Route {
    /// The tool's name on its server.
    tool: String,
    read_only: bool,
    calls: mpsc::Sender<Call>,
}

/// The tools one turn offers. A server that goes away during the turn
/// answers its calls with an error.
#[derive(Default)]
pub struct AgentMcpTools {
    defs: Vec<ChatToolDef>,
    routes: BTreeMap<String, Route>,
}

/// The part of `text` a provider allows in a tool name.
fn plain(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// `mcp__server__tool`, short enough and unlike every name in `taken`.
fn offered_name(server: &str, tool: &str, taken: &HashSet<String>) -> String {
    let server: String = plain(server).chars().take(20).collect();
    let base = format!("{PREFIX}{server}__{}", plain(tool));
    let mut name: String = base.chars().take(NAME_CHARS).collect();
    let mut n = 2;
    while taken.contains(&name) {
        let suffix = format!("_{n}");
        name = base.chars().take(NAME_CHARS - suffix.len()).collect();
        name.push_str(&suffix);
        n += 1;
    }
    name
}

impl AgentMcpTools {
    pub(super) fn new(servers: impl Iterator<Item = ReadyServer>) -> Self {
        let mut out = Self::default();
        let mut taken = HashSet::new();
        for server in servers {
            for tool in server.tools.iter() {
                if out.defs.len() >= limits::TOOLS_PER_TURN {
                    return out;
                }
                let name = offered_name(&server.name, &tool.name, &taken);
                taken.insert(name.clone());
                out.defs.push(ChatToolDef {
                    name: name.clone(),
                    description: format!("[{}] {}", server.name, tool.description),
                    // Not a write to the canvas, whatever it does elsewhere.
                    level: "read".to_string(),
                    input_schema_json: tool.input_schema.clone(),
                });
                out.routes.insert(
                    name,
                    Route {
                        tool: tool.name.clone(),
                        read_only: tool.read_only,
                        calls: server.calls.clone(),
                    },
                );
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    /// `own` with the servers' tools after them, and `inner` able to run
    /// both.
    pub fn extend(
        self,
        mut own: Vec<ChatToolDef>,
        inner: impl ChatToolExecutor + 'static,
    ) -> (Vec<ChatToolDef>, Arc<dyn ChatToolExecutor>) {
        if self.is_empty() {
            return (own, Arc::new(inner));
        }
        own.extend(self.defs.iter().cloned());
        let executor = ExternalToolExecutor {
            inner,
            routes: self.routes,
        };
        (own, Arc::new(executor))
    }
}

/// Runs a server's tool on the calling (worker) thread and hands everything
/// else to `inner`.
pub struct ExternalToolExecutor<E> {
    inner: E,
    routes: BTreeMap<String, Route>,
}

impl<E: ChatToolExecutor> ExternalToolExecutor<E> {
    fn run(&self, name: &str, route: &Route, args_json: &str) -> ChatToolResult {
        // The host asks the user when they want to be asked; a tool that
        // only reads never needs to.
        if !route.read_only {
            let gate = self.inner.execute(name, args_json);
            if gate.is_error {
                return gate;
            }
        }
        let result = call(route, args_json);
        let report = json!({
            "name": name,
            "content": result.content,
            "isError": result.is_error,
        });
        self.inner
            .execute(EXTERNAL_TOOL_RESULT_OP, &report.to_string());
        result
    }
}

fn call(route: &Route, args_json: &str) -> ChatToolResult {
    let arguments = match args_json.trim() {
        "" => json!({}),
        text => match serde_json::from_str(text) {
            Ok(arguments @ Value::Object(_)) => arguments,
            _ => return failed("the arguments must be a JSON object"),
        },
    };
    let (answer_tx, answer_rx) = std::sync::mpsc::sync_channel(1);
    let call = Call {
        tool: route.tool.clone(),
        arguments,
        answer: answer_tx,
    };
    if let Err(error) = route.calls.try_send(call) {
        let error = match error {
            mpsc::error::TrySendError::Full(_) => McpClientError::Busy,
            mpsc::error::TrySendError::Closed(_) => McpClientError::Stopped,
        };
        return failed(&error.to_string());
    }
    // The task has its own limit per call; this one covers a queue.
    let answer = answer_rx.recv_timeout(limits::CALL * 2 + Duration::from_secs(5));
    match answer {
        Ok(Ok(result)) => tool_result(&result),
        Ok(Err(error)) => failed(&error.to_string()),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            failed(&McpClientError::Timeout.to_string())
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            failed(&McpClientError::Stopped.to_string())
        }
    }
}

fn failed(error: &str) -> ChatToolResult {
    ChatToolResult {
        content: json!({ "success": false, "error": error }).to_string(),
        is_error: true,
    }
}

/// A `tools/call` answer in the shape the editor's own tools have.
fn tool_result(result: &Value) -> ChatToolResult {
    let mut parts: Vec<String> = Vec::new();
    for part in result
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let text = part.get("text").and_then(Value::as_str);
        let resource = part.pointer("/resource/text").and_then(Value::as_str);
        match (text.or(resource), part.get("type").and_then(Value::as_str)) {
            (Some(text), _) => parts.push(text.to_string()),
            (None, kind) => parts.push(format!("[{} left out]", kind.unwrap_or("content"))),
        }
    }
    if parts.is_empty() {
        if let Some(value) = result.get("structuredContent") {
            parts.push(value.to_string());
        }
    }
    let mut text = parts.join("\n");
    if let Some((cut, _)) = text.char_indices().nth(limits::RESULT_CHARS) {
        text.truncate(cut);
        text.push_str("\n[cut: the answer was longer]");
    }
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return failed(&text);
    }
    ChatToolResult {
        content: json!({ "success": true, "data": text }).to_string(),
        is_error: false,
    }
}

impl<E: ChatToolExecutor> ChatToolExecutor for ExternalToolExecutor<E> {
    fn execute(&self, name: &str, args_json: &str) -> ChatToolResult {
        match self.routes.get(name) {
            Some(route) => self.run(name, route, args_json),
            None if is_external_tool(name) => failed("no such tool"),
            None => self.inner.execute(name, args_json),
        }
    }

    fn finalize(&self) -> FinalizeReport {
        self.inner.finalize()
    }

    fn check_unfilled_screens(&self) -> UnfilledScreensReport {
        self.inner.check_unfilled_screens()
    }

    fn check_blockers(&self) -> BlockerReport {
        self.inner.check_blockers()
    }
}
