//! Waiting for a server's export against a scripted server (#280).

use std::io::{Read as _, Write as _};
use std::net::TcpListener;

use serde_json::json;

use super::*;

/// What the server does with one request.
enum Answer {
    Tool(Value),
    ToolError(&'static str),
    /// Close the connection without a word.
    HangUp,
}

/// Serves `answers` in order, then nothing listens any more. Returns the
/// port and the requests it saw.
fn server(answers: Vec<Answer>) -> (u16, std::thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let served = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for answer in answers {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut request = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let read = stream.read(&mut chunk).expect("read");
                request.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&request).into_owned();
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .and_then(|length| length.parse::<usize>().ok());
                if length.is_none_or(|length| body.len() >= length) {
                    seen.push(body.to_string());
                    break;
                }
            }
            let (text, is_error) = match answer {
                Answer::Tool(value) => (value.to_string(), false),
                Answer::ToolError(error) => (error.to_string(), true),
                Answer::HangUp => continue,
            };
            let body = json!({"jsonrpc": "2.0", "id": 1, "result":
                {"content": [{"type": "text", "text": text}], "isError": is_error}})
            .to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .expect("reply");
        }
        seen
    });
    (port, served)
}

fn follow(port: u16) -> Follow<'static> {
    Follow {
        server: Server {
            port,
            token: "",
            port_explicit: false,
        },
        export_id: Some("exp-1".into()),
        location: Some("/out dir".into()),
        limit: None,
        patience: Patience {
            quiet: Duration::from_secs(60),
            ..Patience::default()
        },
    }
}

fn impatient(port: u16) -> Follow<'static> {
    Follow {
        patience: Patience {
            gone: Duration::ZERO,
            silence: Duration::ZERO,
            quiet: Duration::from_secs(60),
        },
        ..follow(port)
    }
}

fn status(state: &str, completed: usize) -> Value {
    let mut status = json!({
        "exportId": "exp-1", "state": state, "kind": "frames", "format": "png",
        "output": "/out dir", "timeMs": 0.0,
        "counts": {"expected": 29, "completed": completed, "failed": 0, "pending": 29 - completed},
    });
    if state == "complete" {
        status["manifest"] = "/out dir/.de-export/exp-1.manifest.json".into();
        status["result"] = json!({"directory": "/out dir", "attempted": 29, "failed": []});
    }
    status
}

#[test]
fn an_export_is_followed_to_its_end_and_answers_like_the_tool() {
    let (port, served) = server(vec![
        Answer::Tool(status("running", 0)),
        Answer::Tool(status("running", 12)),
        // One lost answer is not the end of it.
        Answer::HangUp,
        Answer::Tool(status("complete", 29)),
    ]);
    let mut arguments = Map::new();
    arguments.insert("outputDir".into(), "/out dir".into());
    let reply = export_and_follow(follow(port), "export_frames", arguments).expect("ends");
    let reply: Value = serde_json::from_str(&reply).expect("JSON");
    assert_eq!(reply["attempted"], 29);
    assert_eq!(
        (&reply["exportId"], &reply["state"]),
        (&json!("exp-1"), &json!("complete"))
    );
    let seen = served.join().expect("server");
    // One start, under an id the client chose; everything after only asks.
    assert!(seen[0].contains(r#""name":"export_frames""#) && seen[0].contains("exp-1"));
    assert!(seen[0].contains(r#""wait":false"#));
    assert!(seen[1..]
        .iter()
        .all(|body| body.contains("get_export_status")));
}

#[test]
fn a_lost_start_reply_is_followed_by_the_id_it_was_sent_under() {
    let (port, served) = server(vec![
        Answer::HangUp,
        // Not recorded yet: the server is still starting it.
        Answer::ToolError("Error: export exp-1: the server does not know it"),
        Answer::Tool(status("running", 3)),
        Answer::Tool(status("complete", 29)),
    ]);
    let reply = export_and_follow(follow(port), "export_frames", Map::new()).expect("found again");
    let reply: Value = serde_json::from_str(&reply).expect("JSON");
    assert_eq!(reply["state"], "complete");
    let seen = served.join().expect("server");
    let starts = seen.iter().filter(|body| body.contains("export_frames"));
    assert_eq!(starts.count(), 1, "sent once");
}

#[test]
fn an_export_lost_for_good_is_unknown_not_failed() {
    let (port, served) = server(vec![Answer::HangUp]);
    let error =
        export_and_follow(impatient(port), "export_frames", Map::new()).expect_err("no reply");
    served.join().expect("server");
    let message = error.to_string();
    assert!(matches!(error, CliError::StillRunning(_)), "{message}");
    for part in [
        "client stopped waiting",
        "server state unknown",
        "may still be running on the server",
        "files land in /out dir",
        "de export-status exp-1 --output",
        "--follow",
    ] {
        assert!(message.contains(part), "{part:?} missing in {message}");
    }
}

#[test]
fn a_silent_server_ends_the_wait_with_the_last_progress() {
    let (port, served) = server(vec![Answer::HangUp]);
    let error = impatient(port)
        .wait(Some(status("running", 8)), Instant::now(), false)
        .expect_err("silent");
    served.join().expect("server");
    let message = error.to_string();
    assert!(message.contains("server state unknown"), "{message}");
    assert!(message.contains("8 of 29"), "{message}");
}

#[test]
fn a_wait_limit_ends_the_wait_not_the_export() {
    let limited = Follow {
        limit: Some(Duration::ZERO),
        ..follow(1)
    };
    let error = limited
        .wait(Some(status("running", 3)), Instant::now(), false)
        .expect_err("limit");
    assert!(error.to_string().contains("--wait is over"), "{error}");
}

#[test]
fn reattaching_is_patient_from_its_first_question_but_not_with_a_wrong_id() {
    let (port, served) = server(vec![Answer::HangUp, Answer::Tool(status("complete", 29))]);
    export_status(follow(port), true).expect("the second answer counts");
    served.join().expect("server");

    let (port, served) = server(vec![Answer::ToolError("Error: does not know it")]);
    let error = export_status(follow(port), true).expect_err("unknown id");
    served.join().expect("server");
    assert_eq!(error, CliError::Tool("Error: does not know it".into()));
}

#[test]
fn an_interrupted_export_says_how_to_finish_it() {
    let (port, served) = server(vec![Answer::Tool(status("interrupted", 12))]);
    let error = export_status(follow(port), true).expect_err("interrupted");
    served.join().expect("server");
    let message = error.to_string();
    assert!(message.contains("12 of 29"), "{message}");
    assert!(
        message.contains("de export-frames --output-dir"),
        "{message}"
    );
    assert!(message.contains("--export-id exp-1"), "{message}");
}

/// Both end `de` with an error, and still print the report.
#[test]
fn an_export_without_all_its_files_is_an_error_that_says_how_many_landed() {
    for (state, completed) in [("partial", 28), ("failed", 0)] {
        let mut ended = status(state, completed);
        ended["counts"]["failed"] = (29 - completed).into();
        ended["result"] = json!({"attempted": 29, "failed": [{"file": "a.png", "error": "x"}]});
        let (port, served) = server(vec![Answer::Tool(ended)]);
        let error = export_status(follow(port), true).expect_err("not a success");
        served.join().expect("server");
        let message = error.to_string();
        assert!(
            message.contains(&format!("{completed} of 29 files landed")),
            "{message}"
        );
        let CliError::Incomplete { report, .. } = error else {
            panic!("{message}");
        };
        let report: Value = serde_json::from_str(&report).expect("JSON");
        assert_eq!(report["state"], state);
        assert!(report.get("manifest").is_none());
    }
}

#[test]
fn a_failed_deck_keeps_the_servers_reason() {
    let mut failed = status("failed", 0);
    failed["counts"] = json!({"expected": 1, "completed": 0, "failed": 1, "pending": 0});
    failed["error"] = "nothing to export".into();
    let error = follow(1).finished(&failed).expect_err("failed").to_string();
    assert!(
        error.contains("0 of 1 files landed") && error.contains("nothing to export"),
        "{error}"
    );
}

#[test]
fn a_printed_path_is_one_shell_word() {
    assert_eq!(quoted("/out/a-b_1.png"), "/out/a-b_1.png");
    if cfg!(windows) {
        assert_eq!(quoted(r"C:\out"), r"C:\out");
    } else {
        assert_eq!(quoted("/out dir/it's"), r"'/out dir/it'\''s'");
        assert_eq!(quoted(r"/a\b"), r"'/a\b'");
    }
}

#[test]
fn a_server_without_jobs_answers_itself() {
    let old = json!({"directory": "/out dir", "attempted": 2});
    let (port, served) = server(vec![Answer::Tool(old.clone())]);
    let reply = export_and_follow(follow(port), "export_frames", Map::new()).expect("old reply");
    served.join().expect("server");
    assert_eq!(serde_json::from_str::<Value>(&reply).expect("JSON"), old);
}

#[test]
fn a_refused_start_is_the_tools_own_error() {
    let (port, served) = server(vec![Answer::ToolError("Error: nothing to export")]);
    let error = export_and_follow(follow(port), "export_frames", Map::new()).expect_err("refused");
    served.join().expect("server");
    assert_eq!(error, CliError::Tool("Error: nothing to export".into()));
}
