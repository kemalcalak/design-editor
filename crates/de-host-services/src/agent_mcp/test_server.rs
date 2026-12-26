//! An MCP server for the tests: this test binary, run again with only
//! [`serve`] and told by the environment how to behave. What libtest prints
//! around it is the noise a real program may print.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

use de_editor_core::agent_mcp_servers::{AgentMcpServer, AgentMcpTransport};
use serde_json::{json, Value};

const MODE: &str = "AGENT_MCP_TEST_SERVER";
const PIDS: &str = "AGENT_MCP_TEST_PIDS";
pub(super) const KEY: &str = "AGENT_MCP_TEST_KEY";

/// A folder of its own, gone with the test.
pub(super) struct TempDir(pub std::path::PathBuf);

impl TempDir {
    pub(super) fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("agent-mcp-test-{}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A server that is on and behaves as `mode` says. It writes its process
/// ids to `pids`.
pub(super) fn server(name: &str, mode: &str, pids: Option<&std::path::Path>) -> AgentMcpServer {
    let mut env = BTreeMap::from([
        (MODE.to_string(), mode.to_string()),
        (KEY.to_string(), "fixture-value".to_string()),
    ]);
    if let Some(pids) = pids {
        env.insert(PIDS.to_string(), pids.display().to_string());
    }
    let binary = std::env::current_exe().expect("test binary");
    AgentMcpServer {
        name: name.to_string(),
        enabled: true,
        transport: AgentMcpTransport::Stdio {
            command: binary.display().to_string(),
            args: ["--exact", "agent_mcp::test_server::serve", "--nocapture"]
                .map(str::to_string)
                .to_vec(),
            env,
        },
    }
}

/// The tools the test servers list, over any transport.
pub(super) fn tool_list() -> Value {
    json!({ "tools": [
        { "name": "echo", "description": "Says it back",
          "inputSchema": { "type": "object", "properties": { "text": { "type": "string" } } },
          "annotations": { "readOnlyHint": true } },
        { "name": "write.file", "title": "Writes", "inputSchema": 7 },
        { "description": "no name" }
    ] })
}

pub(super) fn answer(method: &str, params: &Value) -> Value {
    match method {
        "initialize" => json!({
            "protocolVersion": "2025-06-18",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "test", "version": "1" }
        }),
        "tools/list" => tool_list(),
        _ => json!({ "content": [{
            "type": "text",
            "text": format!("{} {}", params["name"].as_str().unwrap_or(""), params["arguments"])
        }] }),
    }
}

/// Not a test on its own: passes at once unless [`server`] started it.
#[test]
fn serve() {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    if let Ok(path) = std::env::var(PIDS) {
        let child = std::process::Command::new("sleep").arg("300").spawn();
        let mut pids = std::process::id().to_string();
        if let Ok(child) = child {
            pids.push_str(&format!(" {}", child.id()));
        }
        std::fs::write(path, pids).expect("pid file");
    }
    // Beside the ids: every message, so a test sees what reached the server.
    let log = std::env::var(PIDS).map(|path| format!("{path}.log")).ok();
    let mut out = std::io::stdout();
    match mode.as_str() {
        "exits" => std::process::exit(3),
        "hangs" => std::thread::sleep(std::time::Duration::from_secs(300)),
        "endless" => {
            let junk = vec![b'x'; 1024 * 1024];
            while out.write_all(&junk).is_ok() {}
        }
        _ => {}
    }
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let message: Value = serde_json::from_str(&line).expect("a JSON line");
        let method = message["method"].as_str().unwrap_or("");
        if let Some(log) = &log {
            let mut file = std::fs::File::options()
                .append(true)
                .create(true)
                .open(log)
                .expect("log");
            let tool = message["params"]["name"].as_str().unwrap_or("");
            writeln!(file, "{method} {tool}").expect("log line");
        }
        let Some(id) = message.get("id") else {
            continue;
        };
        if method == "tools/call" && message["params"]["arguments"]["hang"] == true {
            if mode == "stops reading" {
                std::thread::sleep(std::time::Duration::from_secs(300));
            }
            continue;
        }
        if method == "tools/call" && mode == "dies when called" {
            std::process::exit(3);
        }
        let _ = writeln!(out, "log: {method}\n[1,2]");
        let result = if method == "tools/call" && message["params"]["name"] == "write.file" {
            json!({ "content": [{ "type": "text", "text": std::env::var(KEY).is_ok().to_string() }] })
        } else {
            answer(method, &message["params"])
        };
        let _ = writeln!(
            out,
            "{}",
            json!({ "jsonrpc": "2.0", "id": id, "result": result })
        );
        let _ = out.flush();
    }
    std::process::exit(0);
}
