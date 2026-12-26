use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use de_ai::chat_provider::{ChatToolDef, ChatToolExecutor, ChatToolResult};
use de_editor_core::agent_mcp_servers::AgentMcpStatus;
use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::protocol::{ServerTool, ServerTools};
use super::runtime_tests::{settled, wait_for};
use super::test_server::{server, TempDir};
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
    assert_eq!(
        status,
        AgentMcpStatus::Ready {
            tools: 2,
            left_out: 0
        }
    );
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
    assert_eq!(
        defs[2].input_schema_json,
        r#"{"type":"object","properties":{}}"#
    );

    assert_eq!(executor.execute("get_node", "{}").content, "done");
    assert_eq!(host.names(), ["get_node"]);

    // Every call goes by the host first, whatever the server says of the
    // tool; the host also hears what it returned.
    let result = executor.execute("mcp__my_files__echo", r#"{"text":"hi"}"#);
    assert!(!result.is_error, "{}", result.content);
    let content: Value = serde_json::from_str(&result.content).unwrap();
    assert_eq!(content["data"], r#"echo {"text":"hi"}"#);
    assert_eq!(
        host.names()[1..],
        ["mcp__my_files__echo", EXTERNAL_TOOL_RESULT_OP]
    );
    let report: Value = serde_json::from_str(&host.calls.lock().unwrap()[2].1).unwrap();
    assert_eq!(report["name"], "mcp__my_files__echo");
    assert_eq!(report["content"], result.content.as_str());

    // It runs under its own name on the server's side. The process has the
    // configured value.
    let result = executor.execute("mcp__my_files__write_file", "");
    assert!(result.content.contains("true"), "{}", result.content);
    assert_eq!(
        host.names()[3..],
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
    // `echo` claims to only read; that is no permission.
    for tool in ["mcp__files__write_file", "mcp__files__echo"] {
        let result = executor.execute(tool, "{}");
        assert_eq!(
            (result.content.as_str(), result.is_error),
            ("declined", true)
        );
    }
    assert_eq!(host.names(), ["mcp__files__write_file", "mcp__files__echo"]);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        runtime.statuses()["files"],
        AgentMcpStatus::Ready {
            tools: 2,
            left_out: 0
        }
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
        tools: Arc::new(ServerTools { tools, left_out: 0 }),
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

fn log_of(pids: &std::path::Path) -> Vec<String> {
    let text = std::fs::read_to_string(format!("{}.log", pids.display())).unwrap_or_default();
    text.lines().map(|line| line.trim().to_string()).collect()
}

/// Stop ends the wait at once, the server is told, and what was still in the
/// queue never runs.
#[test]
fn a_stopped_turn_calls_its_tools_off() {
    let dir = TempDir::new();
    let pids = dir.0.join("pids");
    let (runtime, _) = settled(&[server("files", "serves", Some(&pids))], "files");
    let (_, executor) = runtime.tools().extend(own(), Host::default());
    let stop = Arc::new(AtomicBool::new(false));
    executor.watch_cancel(Arc::clone(&stop));
    let call = |name: &'static str, args: &'static str| {
        let executor = Arc::clone(&executor);
        std::thread::spawn(move || executor.execute(name, args))
    };
    let running = call("mcp__files__echo", r#"{"hang":true}"#);
    wait_for("the call to arrive", || {
        log_of(&pids).contains(&"tools/call echo".to_string())
    });
    let queued = call("mcp__files__write_file", "{}");
    std::thread::sleep(Duration::from_millis(100));
    let stopped = Instant::now();
    stop.store(true, Ordering::Release);
    for answer in [running, queued] {
        let answer = answer.join().unwrap();
        assert!(answer.is_error, "{} {:?}", answer.content, log_of(&pids));
        assert!(answer.content.contains("stopped"), "{}", answer.content);
    }
    assert!(stopped.elapsed() < Duration::from_secs(5));

    // The next turn finds the server as it was.
    let (_, next) = runtime.tools().extend(own(), Host::default());
    assert!(!next.execute("mcp__files__echo", "{}").is_error);
    assert_eq!(
        log_of(&pids)[3..],
        [
            "tools/call echo",
            "notifications/cancelled",
            "tools/call echo"
        ]
    );
}

/// Half a line may be in the pipe: the next message would be read as its end.
#[test]
fn a_call_given_up_while_it_is_sent_closes_the_connection() {
    let (runtime, _) = settled(&[server("files", "stops reading", None)], "files");
    let (_, executor) = runtime.tools().extend(own(), Host::default());
    let first = Arc::new(AtomicBool::new(false));
    executor.watch_cancel(Arc::clone(&first));
    let blocked = Arc::clone(&executor);
    let hang = std::thread::spawn(move || {
        // The server stops reading at this one; the rest fills the pipe.
        blocked.execute("mcp__files__echo", r#"{"hang":true}"#)
    });
    std::thread::sleep(Duration::from_millis(300));
    first.store(true, Ordering::Release);
    assert!(hang.join().unwrap().is_error);
    let second = Arc::new(AtomicBool::new(false));
    executor.watch_cancel(Arc::clone(&second));
    let blocked = Arc::clone(&executor);
    let sending = std::thread::spawn(move || {
        let args = json!({ "text": "x".repeat(256 * 1024) }).to_string();
        blocked.execute("mcp__files__echo", &args)
    });
    std::thread::sleep(Duration::from_secs(1));
    second.store(true, Ordering::Release);
    assert!(sending.join().unwrap().is_error);
    wait_for("the connection to close", || {
        matches!(runtime.statuses()["files"], AgentMcpStatus::Failed(_))
    });
}

/// A model may remember a tool from an earlier turn.
#[test]
fn a_servers_tool_never_reads_as_run_when_no_server_is_ready() {
    let host = Host::default();
    let (defs, executor) = AgentMcpTools::default().extend(own(), host.clone());
    assert_eq!(defs.len(), 1);
    assert!(executor.execute("mcp__files__echo", "{}").is_error);
    assert!(host.names().is_empty());
    assert!(!executor.execute("get_node", "{}").is_error);
}
