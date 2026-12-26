use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use de_ai::chat_provider::{ChatToolExecutor, ChatToolResult};
use de_editor_core::agent_mcp_servers::{
    AgentMcpFailure, AgentMcpServer, AgentMcpStatus, AgentMcpTransport,
};
use serde_json::{json, Value};

use super::runtime_tests::settled;
use super::test_server::answer;

struct Request {
    method: String,
    /// Lowercase names.
    headers: BTreeMap<String, String>,
    body: Value,
}

struct Reply {
    status: u16,
    headers: String,
    body: String,
}

fn json_reply(id: &Value, result: Value) -> Reply {
    Reply {
        status: 200,
        headers: "content-type: application/json\r\nmcp-session-id: one\r\n".into(),
        body: json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string(),
    }
}

fn status(status: u16, headers: &str) -> Reply {
    Reply {
        status,
        headers: headers.into(),
        body: String::new(),
    }
}

/// An endpoint on this machine that answers with `reply`, and its server.
fn endpoint(reply: impl Fn(&Request) -> Reply + Send + 'static) -> AgentMcpServer {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let method = line.split(' ').next().unwrap_or("").to_string();
            let mut headers = BTreeMap::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                let (name, value) = line.split_once(':').unwrap();
                headers.insert(name.to_lowercase(), value.trim().to_string());
            }
            let length = headers.get("content-length").and_then(|n| n.parse().ok());
            let mut body = vec![0; length.unwrap_or(0)];
            reader.read_exact(&mut body).unwrap();
            let reply = reply(&Request {
                method,
                headers,
                body: serde_json::from_slice(&body).unwrap_or_default(),
            });
            let _ = write!(
                stream,
                "HTTP/1.1 {} X\r\n{}content-length: {}\r\nconnection: close\r\n\r\n{}",
                reply.status,
                reply.headers,
                reply.body.len(),
                reply.body
            );
        }
    });
    AgentMcpServer {
        name: "remote".into(),
        enabled: true,
        transport: AgentMcpTransport::Http {
            url,
            headers: BTreeMap::from([("Authorization".into(), "Bearer fixture-value".into())]),
        },
    }
}

/// The usual answer to a message.
fn served(request: &Request) -> Reply {
    match request.body.get("id") {
        Some(id) => {
            let method = request.body["method"].as_str().unwrap_or("");
            json_reply(id, answer(method, &request.body["params"]))
        }
        None => status(202, ""),
    }
}

struct Host;

impl ChatToolExecutor for Host {
    fn execute(&self, _: &str, _: &str) -> ChatToolResult {
        ChatToolResult {
            content: String::new(),
            is_error: false,
        }
    }
}

#[test]
fn an_endpoint_gets_the_headers_the_session_and_a_goodbye() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    let remote = endpoint(move |request| {
        let header = |name: &str| request.headers.get(name).cloned().unwrap_or_default();
        log.lock().unwrap().push((
            request.method.clone(),
            header("authorization"),
            header("mcp-session-id"),
            header("mcp-protocol-version"),
        ));
        let mut reply = served(request);
        reply.body = reply.body.replace("2025-06-18", "2025-03-26");
        reply
    });
    let (mut runtime, state) = settled(&[remote], "remote");
    assert_eq!(
        state,
        AgentMcpStatus::Ready {
            tools: 2,
            left_out: 0
        }
    );
    let (_, executor) = runtime.tools().extend(Vec::new(), Host);
    let result = executor.execute("mcp__remote__echo", r#"{"a":1}"#);
    assert!(result.content.contains("echo"), "{}", result.content);
    runtime.shutdown();
    let seen = seen.lock().unwrap();
    assert!(seen.iter().all(|entry| entry.1 == "Bearer fixture-value"));
    assert_eq!((seen[0].2.as_str(), seen[0].3.as_str()), ("", ""));
    for entry in &seen[1..] {
        assert_eq!(entry.2, "one", "{entry:?}");
    }
    for entry in &seen[1..seen.len() - 1] {
        assert_eq!(entry.3, "2025-03-26", "the version it answered with");
    }
    assert_eq!(seen.last().unwrap().0, "DELETE");
}

#[test]
fn an_event_stream_answers_like_plain_json() {
    let remote = endpoint(|request| {
        let mut reply = served(request);
        if reply.status == 200 {
            reply.headers = "content-type: text/event-stream; charset=utf-8\r\n".into();
            reply.body = format!(
                ": hello\r\n\r\ndata: {{\"jsonrpc\":\"2.0\",\"method\":\"notifications/x\"}}\n\n\
                 event: message\ndata: {}\n\n",
                reply.body
            );
        }
        reply
    });
    let (_runtime, state) = settled(&[remote], "remote");
    assert_eq!(
        state,
        AgentMcpStatus::Ready {
            tools: 2,
            left_out: 0
        }
    );
}

#[test]
fn what_an_endpoint_does_wrong_has_a_name() {
    let elsewhere = Arc::new(Mutex::new(0));
    let hits = Arc::clone(&elsewhere);
    let other = endpoint(move |request| {
        *hits.lock().unwrap() += 1;
        served(request)
    });
    let AgentMcpTransport::Http { url, .. } = other.transport else {
        unreachable!()
    };
    let page = "content-type: text/html\r\n";
    let cases: [(Reply, AgentMcpFailure); 4] = [
        (status(401, ""), AgentMcpFailure::Refused { status: 401 }),
        (status(404, ""), AgentMcpFailure::Unreachable),
        (
            Reply {
                body: "<html>".into(),
                ..status(200, page)
            },
            AgentMcpFailure::Protocol,
        ),
        (
            status(307, &format!("location: {url}\r\n")),
            AgentMcpFailure::Protocol,
        ),
    ];
    for (reply, failure) in cases {
        let (code, headers, body) = (reply.status, reply.headers, reply.body);
        let remote = endpoint(move |_| Reply {
            status: code,
            headers: headers.clone(),
            body: body.clone(),
        });
        let (_runtime, state) = settled(&[remote], "remote");
        assert_eq!(state, AgentMcpStatus::Failed(failure), "{code}");
    }
    assert_eq!(
        *elsewhere.lock().unwrap(),
        0,
        "a redirect never takes the headers to another address"
    );
}

#[test]
fn a_forgotten_session_is_opened_again_once() {
    let calls = Arc::new(Mutex::new(0));
    let counter = Arc::clone(&calls);
    let remote = endpoint(move |request| {
        if request.body["method"] == "tools/call" {
            let mut calls = counter.lock().unwrap();
            *calls += 1;
            if *calls == 1 {
                return status(404, "");
            }
        }
        served(request)
    });
    let (runtime, _) = settled(&[remote], "remote");
    let (_, executor) = runtime.tools().extend(Vec::new(), Host);
    let result = executor.execute("mcp__remote__echo", "{}");
    assert!(!result.is_error, "{}", result.content);
    assert_eq!(*calls.lock().unwrap(), 2);
}

/// Each POST stands alone: one unreadable answer is that call's own.
#[test]
fn junk_in_one_answer_leaves_the_endpoint_ready() {
    let remote = endpoint(|request| {
        let mut reply = served(request);
        if request.body["params"]["arguments"]["junk"] == true {
            reply.body = "<html>".into();
        }
        reply
    });
    let (runtime, _) = settled(&[remote], "remote");
    let (_, executor) = runtime.tools().extend(Vec::new(), Host);
    let junk = executor.execute("mcp__remote__echo", r#"{"junk":true}"#);
    assert!(junk.is_error && junk.content.contains("not valid"));
    let next = executor.execute("mcp__remote__echo", "{}");
    assert!(!next.is_error, "{}", next.content);
}

/// The page says how many tools a turn goes without.
#[test]
fn tools_past_the_limits_are_counted() {
    let remote = endpoint(|request| {
        let Some(id) = request.body.get("id") else {
            return status(202, "");
        };
        if request.body["method"] != "tools/list" {
            return served(request);
        }
        let mut tools: Vec<Value> = (0..130)
            .map(|n| json!({ "name": format!("t{n}") }))
            .collect();
        tools.push(json!({ "name": "u", "inputSchema": { "oneOf": [] } }));
        json_reply(id, json!({ "tools": tools }))
    });
    let (runtime, state) = settled(&[remote], "remote");
    assert_eq!(
        state,
        AgentMcpStatus::Ready {
            tools: 90,
            left_out: 41
        }
    );
    let (defs, _) = runtime.tools().extend(Vec::new(), Host);
    assert_eq!(defs.len(), 90);
}
