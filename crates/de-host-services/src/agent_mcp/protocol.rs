//! JSON-RPC and MCP messages, and the handshake both transports share.

use serde_json::{json, Value};

use super::error::McpClientError;
use super::limits;

pub(super) const PROTOCOL_VERSION: &str = "2025-06-18";

/// A tool as its server describes it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ServerTool {
    pub name: String,
    pub description: String,
    /// A JSON object, serialized.
    pub input_schema: String,
    /// The server says the tool only reads.
    pub read_only: bool,
}

/// A way to ask a server something. `request` waits without a limit of its
/// own; the supervisor sets one around it.
#[async_trait::async_trait]
pub(super) trait Transport: Send {
    async fn request(&mut self, method: &str, params: Value) -> Result<Value, McpClientError>;
    async fn notify(&mut self, method: &str) -> Result<(), McpClientError>;
    /// Waits until the server ends on its own; never, over HTTP.
    async fn closed(&mut self);
    async fn close(&mut self);
}

pub(super) fn request_message(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

pub(super) fn notification_message(method: &str) -> Value {
    json!({ "jsonrpc": "2.0", "method": method })
}

/// The answer to request `id` in `message`; `None` when it is about
/// something else.
pub(super) fn answer_to(id: u64, message: &Value) -> Option<Result<Value, McpClientError>> {
    if message.get("method").is_some() || message.get("id")?.as_u64()? != id {
        return None;
    }
    Some(match (message.get("result"), message.get("error")) {
        (Some(result), None) => Ok(result.clone()),
        (_, Some(error)) => Err(McpClientError::Rpc {
            code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
        }),
        (None, None) => Err(McpClientError::Protocol),
    })
}

/// What to say to a request the server makes: a ping gets its empty answer,
/// anything else is not offered. `None` when `message` is no request.
pub(super) fn reply_to(message: &Value) -> Option<Value> {
    let method = message.get("method")?.as_str()?;
    let id = message.get("id")?.clone();
    Some(if method == "ping" {
        json!({ "jsonrpc": "2.0", "id": id, "result": {} })
    } else {
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": "Method not found" }
        })
    })
}

/// Initialize the server and read its tools.
pub(super) async fn handshake(
    transport: &mut dyn Transport,
) -> Result<Vec<ServerTool>, McpClientError> {
    let hello = json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {},
        "clientInfo": { "name": "design-editor", "version": env!("CARGO_PKG_VERSION") }
    });
    let answer = transport.request("initialize", hello).await?;
    if !answer.is_object() {
        return Err(McpClientError::Protocol);
    }
    transport.notify("notifications/initialized").await?;
    if answer.pointer("/capabilities/tools").is_none() {
        return Ok(Vec::new());
    }
    let mut tools = Vec::new();
    let mut params = json!({});
    for _ in 0..limits::TOOL_PAGES {
        let page = transport.request("tools/list", params).await?;
        let listed = page
            .get("tools")
            .and_then(Value::as_array)
            .ok_or(McpClientError::Protocol)?;
        tools.extend(listed.iter().filter_map(server_tool));
        tools.truncate(limits::TOOLS_PER_SERVER);
        let next = page.get("nextCursor").and_then(Value::as_str);
        match next {
            Some(cursor) if tools.len() < limits::TOOLS_PER_SERVER => {
                params = json!({ "cursor": cursor });
            }
            _ => break,
        }
    }
    Ok(tools)
}

fn server_tool(tool: &Value) -> Option<ServerTool> {
    let name = tool.get("name")?.as_str()?.to_string();
    if name.is_empty() {
        return None;
    }
    let text = |key: &str| tool.get(key).and_then(Value::as_str);
    let description = text("description").or(text("title")).unwrap_or(&name);
    let schema = tool
        .get("inputSchema")
        .filter(|schema| schema.is_object())
        .map(Value::to_string)
        .filter(|schema| schema.len() <= limits::SCHEMA_BYTES)
        .unwrap_or_else(|| r#"{"type":"object"}"#.to_string());
    Some(ServerTool {
        description: description
            .chars()
            .take(limits::DESCRIPTION_CHARS)
            .collect(),
        input_schema: schema,
        read_only: tool
            .pointer("/annotations/readOnlyHint")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        name,
    })
}
