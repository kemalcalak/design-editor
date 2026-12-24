//! Wire tests: the tool-less routes record each request's usage into the
//! turn's meter (#482). Loopback mock servers only; no real endpoint or key.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc as std_mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use de_ai::chat_usage::UsageMeter;

use super::*;

/// How long a held connection stays open. Far past the bound the silent-stream
/// test checks, so that test holds on a busy machine too (#509).
const HOLD: Duration = Duration::from_secs(60);

/// What the mock does with the connection after writing its body.
#[derive(Clone, Copy, PartialEq)]
enum After {
    Close,
    /// Keep it open, like a server that never sends `[DONE]`.
    Hold,
    /// Cut it short of the announced length, failing the stream.
    Truncate,
}

fn read_request(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        let n = stream.read(&mut chunk).expect("read request");
        buf.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&buf).to_string();
        if n == 0 {
            return text;
        }
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let len = head
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(key, _)| key.eq_ignore_ascii_case("content-length"))
                .and_then(|(_, value)| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if body.len() >= len {
                return text;
            }
        }
    }
}

/// Serve one connection per `(status, body, after)`, in order. The base URL
/// carries `test` so the process-wide refusal memory never crosses tests.
fn serve(test: &str, responses: Vec<(u16, String, After)>) -> (String, std_mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let addr = listener.local_addr().expect("local addr");
    let (req_tx, req_rx) = std_mpsc::channel();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for (status, body, after) in responses {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let _ = req_tx.send(read_request(&mut stream));
            let length = match after {
                After::Close => format!("content-length: {}\r\n", body.len()),
                After::Truncate => format!("content-length: {}\r\n", body.len() + 100),
                After::Hold => String::new(),
            };
            let response = format!(
                "HTTP/1.1 {status} Status\r\ncontent-type: text/event-stream\r\n{length}connection: close\r\n\r\n{body}",
            );
            let _ = stream.write_all(response.as_bytes());
            if after == After::Hold {
                held.push(stream);
            }
        }
        std::thread::sleep(HOLD);
    });
    (format!("http://{addr}/{test}/v1"), req_rx)
}

fn sse(events: &[&str]) -> String {
    events
        .iter()
        .map(|data| format!("data: {data}\n\n"))
        .collect()
}

const TEXT: &str = r#"{"choices":[{"delta":{"content":"done"}}]}"#;
const STOP: &str = r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#;
const USAGE: &str = r#"{"choices":[],"usage":{"prompt_tokens":1200,"completion_tokens":34}}"#;

/// Run one tool-less turn, checking that the meter already holds the request
/// when `Done` arrives.
fn run(kind: BuiltinAgentKind, base_url: String) -> (Vec<ChatDelta>, Arc<UsageMeter>) {
    let config = BuiltinAgentConfig {
        id: "usage-test".into(),
        preset: de_editor_core::BuiltinAgentPresetKey::Custom,
        display_name: "Usage test".into(),
        kind,
        api_key: "sk-test".into(),
        models: vec!["test-model".into()],
        base_url,
        enabled: true,
    };
    let meter = Arc::new(UsageMeter::new());
    let mut provider = ConfiguredBuiltinProvider::from_builtin_agent(&config)
        .expect("ready test provider")
        .with_usage_meter(Arc::clone(&meter));
    provider.min_gap = Duration::ZERO;
    provider.max_retries = 0;
    let mut deltas = Vec::new();
    for delta in provider.send(ChatRequest {
        system_prompt: "You are a design editor.".into(),
        user_message: "hello".into(),
        max_output_tokens: 64,
        ..Default::default()
    }) {
        if matches!(delta, ChatDelta::Done { .. }) {
            assert!(meter.requests() > 0, "usage must precede Done");
        }
        deltas.push(delta);
    }
    (deltas, meter)
}

fn assert_reply(deltas: &[ChatDelta]) {
    assert!(
        matches!(
            deltas,
            [
                ChatDelta::TextDelta(text),
                ChatDelta::Done {
                    stop_reason: StopReason::EndTurn
                }
            ] if text == "done"
        ),
        "{deltas:?}"
    );
}

fn assert_usage(meter: &UsageMeter, requests: u64) {
    assert_eq!(meter.requests(), requests);
    assert_eq!(meter.total().input_tokens, Some(1200));
    assert_eq!(meter.total().output_tokens, Some(34));
}

#[test]
fn openai_route_asks_for_usage_and_reads_the_chunk_after_the_finish() {
    let (base, requests) = serve(
        "openai",
        vec![(200, sse(&[TEXT, STOP, USAGE, "[DONE]"]), After::Close)],
    );
    let (deltas, meter) = run(BuiltinAgentKind::OpenAiCompat, base);
    let request = requests.recv().expect("captured request");
    assert!(
        request.contains(r#""stream_options":{"include_usage":true}"#),
        "{request}"
    );
    assert_reply(&deltas);
    assert_usage(&meter, 1);
}

#[test]
fn openai_route_retries_once_without_a_refused_stream_options() {
    let (base, requests) = serve(
        "openai-refusal",
        vec![
            (400, "{}".into(), After::Close),
            (200, sse(&[TEXT, STOP, USAGE, "[DONE]"]), After::Close),
        ],
    );
    let (deltas, meter) = run(BuiltinAgentKind::OpenAiCompat, base);
    let refused = requests.recv().expect("refused request");
    assert!(refused.contains("stream_options"), "{refused}");
    let retried = requests.recv().expect("retried request");
    assert!(!retried.contains("stream_options"), "{retried}");
    assert_reply(&deltas);
    assert_usage(&meter, 2);
}

#[test]
fn openai_usage_in_the_finish_chunk_ends_the_turn_there() {
    let finish = r#"{"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":1200,"completion_tokens":34}}"#;
    // Must never be read: it would replace the counts above.
    let later = r#"{"choices":[],"usage":{"prompt_tokens":9,"completion_tokens":9}}"#;
    let (base, _requests) = serve(
        "openai-finish-usage",
        vec![(200, sse(&[TEXT, finish, later]), After::Hold)],
    );
    let (deltas, meter) = run(BuiltinAgentKind::OpenAiCompat, base);
    assert_reply(&deltas);
    assert_usage(&meter, 1);
}

#[test]
fn openai_silent_stream_after_the_finish_is_bounded() {
    let (base, _requests) = serve(
        "openai-silent",
        vec![(200, sse(&[TEXT, STOP]), After::Hold)],
    );
    let started = Instant::now();
    let (deltas, meter) = run(BuiltinAgentKind::OpenAiCompat, base);
    assert!(started.elapsed() < HOLD * 2 / 3);
    assert_reply(&deltas);
    assert_eq!(meter.requests(), 1);
    assert!(!meter.total().reported());
}

#[test]
fn a_refused_request_is_counted_without_usage() {
    let (base, _requests) = serve("anthropic-refused", vec![(401, "{}".into(), After::Close)]);
    let (deltas, meter) = run(BuiltinAgentKind::Anthropic, base);
    assert!(matches!(deltas.first(), Some(ChatDelta::Error(_))));
    assert_eq!(meter.requests(), 1);
    assert!(!meter.total().reported());
}

const START: &str =
    r#"{"type":"message_start","message":{"usage":{"input_tokens":1200,"output_tokens":1}}}"#;

#[test]
fn anthropic_route_records_input_and_output_usage() {
    let (base, _requests) = serve(
        "anthropic",
        vec![(
            200,
            sse(&[
                START,
                r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"done"}}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":34}}"#,
                r#"{"type":"message_stop"}"#,
            ]),
            After::Close,
        )],
    );
    let (deltas, meter) = run(BuiltinAgentKind::Anthropic, base);
    assert_reply(&deltas);
    assert_usage(&meter, 1);
}

#[test]
fn a_stream_failing_midway_records_what_was_reported() {
    let (base, _requests) = serve(
        "anthropic-truncated",
        vec![(200, sse(&[START]), After::Truncate)],
    );
    let (deltas, meter) = run(BuiltinAgentKind::Anthropic, base);
    assert!(matches!(deltas.first(), Some(ChatDelta::Error(_))));
    assert_eq!(meter.requests(), 1);
    assert_eq!(meter.total().input_tokens, Some(1200));
}
