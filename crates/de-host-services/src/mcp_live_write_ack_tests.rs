//! A UI thread slow to take or to finish a write (#503), through the real
//! `serve_connection` router. `wake_ui` runs on the connection thread right
//! after a request is queued, so the fake UI below decides what happened to
//! the write before the connection starts waiting, whatever the machine's
//! load.

use super::busy_tests::serve_waking;
use super::tests::fresh_mcp_server;
use super::*;

const INSERT: &str = r##"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"insert_node","arguments":{"parent":null,"data":{"type":"rectangle","name":"Card","x":1,"y":2,"width":100,"height":50}}}}"##;
const SET_PAGE: &str = r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"set_active_page","arguments":{"index":"0"}}}"#;

/// Long enough that no test waits it out.
const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(1);

/// What the fake UI does with the n-th write it is handed.
#[derive(Clone, Copy)]
enum OnWrite {
    /// Leave it queued.
    Ignore,
    /// Start it and answer after the connection's first wait.
    AnswerLate { applied: bool },
    /// Start it and never answer.
    Hang,
}

/// Serve `body` against a fake UI; returns the reply and the writes the UI
/// was handed, as they were queued.
fn serve_with(
    body: &str,
    waits: WriteWaits,
    on_write: &'static [OnWrite],
) -> (String, Vec<UiRequest>) {
    let (req_tx, req_rx) = mpsc::channel();
    let req_rx = Mutex::new(req_rx);
    let writes: Arc<Mutex<Vec<UiRequest>>> = Default::default();
    let seen = Arc::clone(&writes);
    let wake_ui: UiWake = Arc::new(move || {
        while let Ok(request) = req_rx.lock().unwrap().try_recv() {
            match &request {
                UiRequest::Snapshot { ack, .. } => {
                    let mut state = EditorState::starter();
                    let snapshot =
                        de_editor_core::request_snapshot::shared_snapshot(&mut state, None);
                    let _ = ack.send(LiveSnapshot {
                        snapshot,
                        document_epoch: 0,
                    });
                }
                UiRequest::Apply { claim, ack, .. } => {
                    let mut seen = seen.lock().unwrap();
                    match on_write[seen.len()] {
                        OnWrite::Ignore => {}
                        OnWrite::Hang => assert!(claim.take()),
                        OnWrite::AnswerLate { applied } => {
                            assert!(claim.take());
                            let ack = ack.clone();
                            thread::spawn(move || {
                                thread::sleep(SHORT * 30);
                                let _ = ack.send(WriteAnswer::from(applied));
                            });
                        }
                    }
                    seen.push(request);
                }
                _ => panic!("only snapshots and writes are expected"),
            }
        }
    });
    let mut shared = LiveShared::default();
    shared.write_waits = waits;
    let reply = serve_waking(body, &req_tx, &shared, &wake_ui);
    let writes = std::mem::take(&mut *writes.lock().unwrap());
    (reply, writes)
}

fn json(reply: &str) -> serde_json::Value {
    serde_json::from_str(reply).unwrap_or_else(|e| panic!("{e}: {reply}"))
}

#[test]
fn a_write_the_ui_never_started_is_withdrawn_and_never_applies() {
    for call in [INSERT, SET_PAGE] {
        let waits = WriteWaits {
            queued: SHORT,
            started: LONG,
        };
        let (reply, writes) = serve_with(call, waits, &[OnWrite::Ignore]);
        let reply = json(&reply);
        assert_eq!(reply["error"]["data"]["reason"], "editor-busy", "{reply}");
        assert!(reply["error"]["data"]["retryAfterMs"].is_u64(), "{reply}");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains("will not be applied"), "{message}");

        // The UI comes back to its queue after the client was told so.
        assert_eq!(writes.len(), 1);
        let (req_tx, req_rx) = mpsc::channel();
        let (stop_tx, _stop_rx) = mpsc::channel();
        let mut server = fresh_mcp_server(req_rx, stop_tx);
        let mut state = EditorState::starter();
        let before = serde_json::to_string(&state.doc).unwrap();
        for write in writes {
            req_tx.send(write).expect("queue");
        }
        assert_eq!(server.pump(&mut state), McpPumpOutcome::default());
        assert_eq!(serde_json::to_string(&state.doc).unwrap(), before);
        assert!(!state.history.can_undo());
    }
}

#[test]
fn a_write_acknowledged_after_the_wait_reports_its_real_result() {
    let waits = WriteWaits {
        queued: SHORT,
        started: LONG,
    };
    let (reply, _) = serve_with(INSERT, waits, &[OnWrite::AnswerLate { applied: true }]);
    let reply = json(&reply);
    assert!(reply.get("error").is_none(), "{reply}");
    assert_ne!(reply["result"]["isError"], true, "{reply}");

    let (reply, _) = serve_with(INSERT, waits, &[OnWrite::AnswerLate { applied: false }]);
    let reply = json(&reply);
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert!(reply.to_string().contains("host rejected command"));
}

#[test]
fn a_write_never_acknowledged_says_not_to_retry() {
    let waits = WriteWaits {
        queued: SHORT,
        started: SHORT,
    };
    for call in [INSERT, SET_PAGE] {
        let (reply, _) = serve_with(call, waits, &[OnWrite::Hang]);
        let reply = json(&reply);
        assert_eq!(
            reply["error"]["data"],
            serde_json::json!({ "reason": "write-in-progress" }),
            "no retry hint: {reply}"
        );
        let message = reply["error"]["message"].as_str().unwrap();
        for part in ["still applying", "Do not retry", "Read the document"] {
            assert!(message.contains(part), "{message}");
        }
        assert!(!reply.to_string().contains("rejected"), "{reply}");
    }
}

/// Two calls in one body: "retry" for the whole message would repeat the
/// first, so each call keeps its own answer.
#[test]
fn a_write_withdrawn_behind_one_that_landed_keeps_both_answers() {
    let waits = WriteWaits {
        queued: SHORT,
        started: LONG,
    };
    let on_write = &[OnWrite::AnswerLate { applied: true }, OnWrite::Ignore];
    let body = format!("{INSERT}\n{}", INSERT.replace("\"id\":7", "\"id\":9"));
    let (reply, writes) = serve_with(&body, waits, on_write);
    assert_eq!(writes.len(), 2);
    let replies: Vec<_> = reply.lines().map(json).collect();
    assert_eq!(replies.len(), 2, "{reply}");
    assert_ne!(replies[0]["result"]["isError"], true, "{reply}");
    assert_eq!(replies[1]["result"]["isError"], true, "{reply}");
}

#[test]
fn only_one_side_ever_gets_a_write() {
    for _ in 0..200 {
        let claim = WriteClaim::default();
        let other = claim.clone();
        let ui = thread::spawn(move || other.take());
        let connection = claim.take();
        assert_ne!(ui.join().expect("ui"), connection);
        assert!(!claim.take());
    }
}

/// The client is answered before `de` (`de_rpc_transport::POST_TIMEOUT`, 60 s)
/// and common MCP clients give up.
#[test]
fn the_waits_end_before_the_client_gives_up() {
    let WriteWaits { queued, started } = WriteWaits::default();
    assert!(queued + started < Duration::from_secs(60));
}
