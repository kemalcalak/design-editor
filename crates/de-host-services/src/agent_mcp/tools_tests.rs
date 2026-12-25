use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use de_ai::chat_provider::{ChatToolDef, ChatToolExecutor, ChatToolResult};
use de_editor_core::agent_mcp_servers::AgentMcpStatus;
use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::protocol::ServerTool;
use super::runtime_tests::{settled, wait_for};
use super::test_server::server;
use super::tools::{AgentMcpTools, ReadyServer};
use super::{is_external_tool, EXTERNAL_TOOL_RESULT_OP};

/// Stands in for the editor: records what reaches it.
#[derive(Clone, Default)]
struct Host {
    calls: Arc<Mutex<Vec<(String, String)>>>,
    refuses: bool,
}

impl ChatToolExecutor for Host {
    fn execute(&self, name: &str, args_json: &str) -> ChatToolResult {
        let mut calls = self.calls.lock().unwrap();
        calls.push((name.to_string(), args_json.to_string()));
        ChatToolResult {
            content: if self.refuses { "declined" } else { "done" }.to_string(),
            is_error: self.refuses && is_external_tool(name),
        }
    }
}

impl Host {
    fn names(&self) -> Vec<String> {
        let calls = self.calls.lock().unwrap();
        calls.iter().map(|(name, _)| name.clone()).collect()
    }
}

fn own() -> Vec<ChatToolDef> {
    vec![ChatToolDef {
        name: "get_node".into(),
        description: String::new(),
        level: "read".into(),
        input_schema_json: "{}".into(),
    }]
}

#[test]
fn a_turn_calls_the_servers_tools_and_the_editors() {
    let (runtime, status) = settled(&[server("my files", "serves", None)], "my files");
    assert_eq!(status, AgentMcpStatus::Ready { tools: 2 });
    let host = Host::default();
    let (defs, executor) = runtime.tools().extend(own(), host.clone());
    let names: Vec<&str> = defs.iter().map(|def| def.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "get_node",
            "mcp__my_files__echo",
            "mcp__my_files__write_file"
        ]
    );
    assert!(defs[2].description.contains("Writes"));
    assert_eq!(defs[2].input_schema_json, r#"{"type":"object"}"#);

    assert_eq!(executor.execute("get_node", "{}").content, "done");
    assert_eq!(host.names(), ["get_node"]);

    // A tool that only reads runs without asking; the host still hears
    // what it returned.
    let result = executor.execute("mcp__my_files__echo", r#"{"text":"hi"}"#);
    assert!(!result.is_error, "{}", result.content);
    let content: Value = serde_json::from_str(&result.content).unwrap();
    assert_eq!(content["data"], r#"echo {"text":"hi"}"#);
    assert_eq!(host.names(), ["get_node", EXTERNAL_TOOL_RESULT_OP]);
    let report: Value = serde_json::from_str(&host.calls.lock().unwrap()[1].1).unwrap();
    assert_eq!(report["name"], "mcp__my_files__echo");
    assert_eq!(report["content"], result.content.as_str());

    // Any other asks first, under its own name on the server's side. The
    // process has the configured value.
    let result = executor.execute("mcp__my_files__write_file", "");
    assert!(result.content.contains("true"), "{}", result.content);
    assert_eq!(
        host.names()[2..],
        ["mcp__my_files__write_file", EXTERNAL_TOOL_RESULT_OP]
    );

    assert!(executor.execute("mcp__my_files__gone", "{}").is_error);
    assert!(executor.execute("mcp__my_files__echo", "[1]").is_error);
}

#[test]
fn a_call_the_user_declines_never_reaches_the_server() {
    let (runtime, _) = settled(&[server("files", "dies when called", None)], "files");
    let host = Host {
        refuses: true,
        ..Default::default()
    };
    let (_, executor) = runtime.tools().extend(own(), host.clone());
    let result = executor.execute("mcp__files__write_file", "{}");
    assert_eq!(
        (result.content.as_str(), result.is_error),
        ("declined", true)
    );
    assert_eq!(host.names(), ["mcp__files__write_file"]);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        runtime.statuses()["files"],
        AgentMcpStatus::Ready { tools: 2 }
    );
}

#[test]
fn a_server_that_dies_in_a_call_answers_with_an_error() {
    let (runtime, _) = settled(&[server("files", "dies when called", None)], "files");
    let (_, executor) = runtime.tools().extend(own(), Host::default());
    let result = executor.execute("mcp__files__echo", "{}");
    assert!(result.is_error);
    assert!(result.content.contains("not running"), "{}", result.content);
    wait_for("the failure", || {
        matches!(runtime.statuses()["files"], AgentMcpStatus::Failed(_))
    });
    assert!(executor.execute("mcp__files__echo", "{}").is_error);
}

fn tool(name: &str) -> ServerTool {
    ServerTool {
        name: name.into(),
        description: String::new(),
        input_schema: "{}".into(),
        read_only: true,
    }
}

#[test]
fn offered_names_fit_every_provider_and_never_collide() {
    let long = "a".repeat(90);
    let (calls, _rx) = mpsc::channel(1);
    let servers = [
        (
            "a b",
            vec![
                tool("x.y"),
                tool("x_y"),
                tool(&long),
                tool(&format!("{long}b")),
            ],
        ),
        ("a_b", vec![tool("x_y"); 200]),
    ];
    let tools = AgentMcpTools::new(servers.into_iter().map(|(name, tools)| ReadyServer {
        name: name.into(),
        tools: Arc::new(tools),
        calls: calls.clone(),
    }));
    let (defs, _) = tools.extend(Vec::new(), Host::default());
    assert_eq!(defs.len(), super::limits::TOOLS_PER_TURN);
    let names: HashSet<&str> = defs.iter().map(|def| def.name.as_str()).collect();
    assert_eq!(names.len(), defs.len());
    for name in names {
        assert!(name.len() <= 64 && is_external_tool(name), "{name}");
        assert!(name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    }
}

#[test]
fn an_error_never_repeats_a_configured_value() {
    let (runtime, _) = settled(&[server("files", "dies when called", None)], "files");
    let (_, executor) = runtime.tools().extend(own(), Host::default());
    let result = executor.execute("mcp__files__echo", &json!({}).to_string());
    assert!(!result.content.contains("fixture-value"));
    assert!(!format!("{:?}", runtime.statuses()).contains("fixture-value"));
}
