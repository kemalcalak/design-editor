//! The servers' tools as a chat turn sees them.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use de_ai::chat_provider::{
    BlockerReport, ChatToolDef, ChatToolExecutor, ChatToolResult, FinalizeReport,
    UnfilledScreensReport,
};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};

use super::error::McpClientError;
use super::limits;
use super::protocol::ServerTools;
use super::supervisor::{Call, CancelFlag};
use crate::chat_runtime::block_on_anywhere;

/// Reserved pseudo-tool: tells the host what an external call returned, so
/// its transcript card gets its result. The arguments are
/// `{"name", "content", "isError"}`.
pub const EXTERNAL_TOOL_RESULT_OP: &str = "__external_tool_result";

const PREFIX: &str = "mcp__";
const NAME_CHARS: usize = 64;
const CANCEL_POLL: Duration = Duration::from_millis(30);

/// Whether `name` is a tool of one of the user's servers. The host answers
/// such a call with permission to run it, never by running it.
pub fn is_external_tool(name: &str) -> bool {
    name.starts_with(PREFIX)
}

pub(super) struct ReadyServer {
    pub name: String,
    pub tools: Arc<ServerTools>,
    pub calls: mpsc::Sender<Call>,
}

struct Route {
    /// The tool's name on its server.
    tool: String,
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
            for tool in server.tools.tools.iter() {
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
    /// both. A model may still name a server's tool from an earlier turn
    /// when none is ready; that answers with an error, never as if it ran.
    pub fn extend(
        self,
        mut own: Vec<ChatToolDef>,
        inner: impl ChatToolExecutor + 'static,
    ) -> (Vec<ChatToolDef>, Arc<dyn ChatToolExecutor>) {
        own.extend(self.defs.iter().cloned());
        let executor = ExternalToolExecutor {
            inner,
            routes: self.routes,
            cancel: Mutex::default(),
        };
        (own, Arc::new(executor))
    }
}

/// Runs a server's tool on the calling (worker) thread and hands everything
/// else to `inner`.
pub struct ExternalToolExecutor<E> {
    inner: E,
    routes: BTreeMap<String, Route>,
    /// Raised when the turn is stopped.
    cancel: Mutex<Option<CancelFlag>>,
}

impl<E: ChatToolExecutor> ExternalToolExecutor<E> {
    fn run(&self, name: &str, route: &Route, args_json: &str) -> ChatToolResult {
        // The host asks the user when they want to be asked. A server's own
        // word that a tool only reads does not count.
        let gate = self.inner.execute(name, args_json);
        if gate.is_error {
            return gate;
        }
        let cancel = self
            .cancel
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let result = call(route, args_json, cancel);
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

/// Resolves when `cancel` is raised. The flag has no waker; a stopped turn is
/// noticed within a moment.
async fn raised(cancel: Option<CancelFlag>) {
    let Some(cancel) = cancel else {
        return std::future::pending().await;
    };
    while !cancel.load(Ordering::Acquire) {
        tokio::time::sleep(CANCEL_POLL).await;
    }
}

fn call(route: &Route, args_json: &str, cancel: Option<CancelFlag>) -> ChatToolResult {
    let arguments = match args_json.trim() {
        "" => json!({}),
        text => match serde_json::from_str(text) {
            Ok(arguments @ Value::Object(_)) => arguments,
            _ => return failed("the arguments must be a JSON object"),
        },
    };
    let (answer_tx, answer_rx) = oneshot::channel();
    let call = Call {
        tool: route.tool.clone(),
        arguments,
        answer: answer_tx,
        cancel: cancel.clone(),
    };
    // Dropping `answer_rx`, on every way out, calls the request off.
    let answer = block_on_anywhere(async {
        tokio::select! {
            biased;
            () = raised(cancel) => Err(McpClientError::Cancelled),
            answer = async {
                route.calls.try_send(call).map_err(|error| match error {
                    mpsc::error::TrySendError::Full(_) => McpClientError::Busy,
                    mpsc::error::TrySendError::Closed(_) => McpClientError::Stopped,
                })?;
                answer_rx.await.unwrap_or(Err(McpClientError::Stopped))
            } => answer,
            // The task has its own limit per call; this one covers a queue.
            () = tokio::time::sleep(limits::CALL * 2 + Duration::from_secs(5)) => {
                Err(McpClientError::Timeout)
            }
        }
    });
    match answer {
        Ok(result) => tool_result(&result),
        Err(error) => failed(&error.to_string()),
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

    fn watch_cancel(&self, cancel: Arc<AtomicBool>) {
        self.inner.watch_cancel(Arc::clone(&cancel));
        *self.cancel.lock().unwrap_or_else(PoisonError::into_inner) = Some(cancel);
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
