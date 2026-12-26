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
    /// A JSON object, serialized: an object type with its properties.
    pub input_schema: String,
}

/// What a server listed.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct ServerTools {
    pub tools: Vec<ServerTool>,
    /// Listed, but not offered: too many, or with arguments no provider
    /// takes.
    pub left_out: usize,
}

/// A way to ask a server something. `request` waits without a limit of its
/// own; the supervisor sets one around it.
#[async_trait::async_trait]
pub(super) trait Transport: Send {
    async fn request(&mut self, method: &str, params: Value) -> Result<Value, McpClientError>;
    async fn notify(&mut self, method: &str, params: Option<Value>) -> Result<(), McpClientError>;
    /// Tell the server that nobody waits for the last request any more. An
    /// error means the connection cannot carry another message.
    async fn give_up(&mut self) -> Result<(), McpClientError>;
    /// The protocol version the server answered `initialize` with.
    fn negotiated(&mut self, _version: &str) {}
    /// Whether an unreadable answer spoils only its own request.
    fn answers_apart(&self) -> bool {
        false
    }
    /// Waits until the server ends on its own; never, over HTTP.
    async fn closed(&mut self);
    async fn close(&mut self);
}

pub(super) fn request_message(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

pub(super) fn notification_message(method: &str, params: Option<Value>) -> Value {
    let mut message = json!({ "jsonrpc": "2.0", "method": method });
    if let Some(params) = params {
        message["params"] = params;
    }
    message
}

/// The notification that request `id` is no longer wanted.
pub(super) const CANCELLED: &str = "notifications/cancelled";

pub(super) fn cancelled_params(id: u64) -> Option<Value> {
    Some(json!({ "requestId": id, "reason": "the turn was stopped or the call took too long" }))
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
) -> Result<ServerTools, McpClientError> {
    let hello = json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {},
        "clientInfo": { "name": "design-editor", "version": env!("CARGO_PKG_VERSION") }
    });
    let answer = transport.request("initialize", hello).await?;
    if !answer.is_object() {
        return Err(McpClientError::Protocol);
    }
    let version = answer.get("protocolVersion").and_then(Value::as_str);
    transport.negotiated(version.unwrap_or(PROTOCOL_VERSION));
    transport.notify("notifications/initialized", None).await?;
    if answer.pointer("/capabilities/tools").is_none() {
        return Ok(ServerTools::default());
    }
    let mut out = ServerTools::default();
    let mut params = json!({});
    for _ in 0..limits::TOOL_PAGES {
        let page = transport.request("tools/list", params).await?;
        let listed = page
            .get("tools")
            .and_then(Value::as_array)
            .ok_or(McpClientError::Protocol)?;
        for tool in listed {
            match server_tool(tool) {
                Some(Ok(tool)) if out.tools.len() < limits::TOOLS_PER_SERVER => {
                    out.tools.push(tool);
                }
                Some(_) => out.left_out += 1,
                None => {}
            }
        }
        let next = page.get("nextCursor").and_then(Value::as_str);
        match next {
            Some(cursor) if out.tools.len() < limits::TOOLS_PER_SERVER => {
                params = json!({ "cursor": cursor });
            }
            _ => break,
        }
    }
    Ok(out)
}

/// Its arguments cannot be offered to a provider.
#[derive(Debug, PartialEq)]
struct Unsupported;

/// Providers take a tool's arguments only as an object with properties, and
/// one refused tool fails the whole request: fill in what is missing, and
/// refuse alternatives at the top level.
fn offered_schema(schema: Option<&Value>) -> Result<String, Unsupported> {
    let mut schema = schema
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let refused = ["anyOf", "oneOf", "allOf", "enum", "not"];
    if refused.iter().any(|key| schema.contains_key(*key)) {
        return Err(Unsupported);
    }
    schema.insert("type".into(), "object".into());
    if !schema.get("properties").is_some_and(Value::is_object) {
        schema.insert("properties".into(), json!({}));
    }
    let text = Value::Object(schema).to_string();
    if text.len() > limits::SCHEMA_BYTES {
        return offered_schema(None);
    }
    Ok(text)
}

/// `None` for an entry without a name, which is no tool.
fn server_tool(tool: &Value) -> Option<Result<ServerTool, Unsupported>> {
    let name = tool.get("name")?.as_str()?.to_string();
    if name.is_empty() {
        return None;
    }
    let text = |key: &str| tool.get(key).and_then(Value::as_str);
    let description = text("description").or(text("title")).unwrap_or(&name);
    let input_schema = match offered_schema(tool.get("inputSchema")) {
        Ok(schema) => schema,
        Err(unsupported) => return Some(Err(unsupported)),
    };
    Some(Ok(ServerTool {
        description: description
            .chars()
            .take(limits::DESCRIPTION_CHARS)
            .collect(),
        input_schema,
        name,
    }))
}

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
