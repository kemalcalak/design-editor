//! `de export-frames` against a real live MCP server, across a client that
//! stops waiting and one that is killed (#280).
//!
//! The server runs one export at a time, so an export stuck on a named pipe
//! keeps the 29-frame one behind it running for as long as a test needs.
#![cfg(all(unix, feature = "agent"))]

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use de_editor_core::EditorState;
use de_host_services::mcp_live::McpLiveServer;
use serde_json::{json, Value};

const FRAMES: usize = 29;

fn document() -> EditorState {
    let frame = |i: usize| {
        json!({"type": "frame", "id": format!("f{i}"), "name": format!("Frame {i}"),
               "x": i * 60, "y": 0, "width": 40, "height": 30,
               "fill": [{"type": "solid", "color": "#3366cc"}]})
    };
    let doc = json!({"version": "1.0.0", "children": (0..FRAMES).map(frame).collect::<Vec<_>>()});
    let doc = jian_ops_schema::load_str(&doc.to_string()).expect("fixture");
    EditorState::from_document(doc.value)
}

/// A live server with a thread standing in for the editor's UI loop.
struct Editor {
    port: u16,
    stop: Arc<AtomicBool>,
    ui: Option<std::thread::JoinHandle<()>>,
}

impl Editor {
    fn start() -> Self {
        let mut server = McpLiveServer::start(0).expect("server");
        let port = server.port();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let ui = std::thread::spawn(move || {
            let mut state = document();
            while !stopped.load(Ordering::Acquire) {
                server.pump(&mut state);
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        Self {
            port,
            stop,
            ui: Some(ui),
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_de"));
        command.args(args).args(["--port", &self.port.to_string()]);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("de runs")
    }

    fn json(&self, args: &[&str]) -> Value {
        let output = self.run(args);
        assert!(output.status.success(), "{args:?}: {output:?}");
        serde_json::from_slice(&output.stdout).expect("JSON on stdout")
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(ui) = self.ui.take() {
            let _ = ui.join();
        }
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let name = format!("de-export-e2e-{tag}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }
    fn arg(&self) -> &str {
        self.0.to_str().expect("UTF-8")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A deck export writing into a pipe nobody reads yet.
fn hold_the_server(editor: &Editor, dir: &Path) -> PathBuf {
    let pipe = dir.join("held.pdf");
    let made = Command::new("mkfifo").arg(&pipe).status().expect("mkfifo");
    assert!(made.success());
    let args = json!({"format": "pdf", "outputPath": pipe, "exportId": held_id(), "wait": false});
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                      "params": {"name": "export_deck", "arguments": args}});
    let reply = de_rpc_transport::TcpJsonRpc::local_mcp(editor.port)
        .post_raw(&body.to_string(), Duration::from_secs(20))
        .expect("held export starts");
    assert!(reply.body.contains("running"), "{}", reply.body);
    pipe
}

fn held_id() -> String {
    format!("exp-held-{:?}", std::thread::current().id())
        .replace(['(', ')'], "")
        .to_string()
}

/// Read the pipe empty, which lets the held export end.
fn release(pipe: &Path) {
    let mut bytes = Vec::new();
    let mut file = std::fs::File::open(pipe).expect("pipe");
    file.read_to_end(&mut bytes).expect("drained");
    assert!(bytes.starts_with(b"%PDF"));
}

fn images(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .expect("output folder")
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "png"))
        .count()
}

#[test]
fn export_frames_answers_with_a_complete_export() {
    let editor = Editor::start();
    let out = TempDir::new("complete");
    let reply = editor.json(&["export-frames", "--output-dir", out.arg()]);
    assert_eq!(reply["attempted"], FRAMES);
    assert_eq!(reply["state"], "complete");
    assert!(Path::new(reply["manifest"].as_str().expect("manifest")).is_file());
    assert_eq!(images(&out.0), FRAMES);

    let deck = out.0.join("deck.html");
    let deck = deck.to_str().expect("UTF-8");
    let reply = editor.json(&["export-deck", "--output", deck, "--format", "html"]);
    assert_eq!(
        (&reply["slides"], &reply["state"]),
        (&json!(FRAMES), &json!("complete"))
    );
}

/// Partial and failed exports still print their report, and exit 1.
#[test]
fn an_incomplete_export_exits_non_zero() {
    let editor = Editor::start();
    let out = TempDir::new("incomplete");
    let plan = editor.json(&["export-frames", "--output-dir", out.arg()]);
    let files: Vec<PathBuf> = plan["written"]
        .as_array()
        .expect("written")
        .iter()
        .map(|file| out.0.join(file.as_str().expect("name")))
        .collect();
    // Folders where the files go: one of them, then all.
    for (blocked, state, landed) in [(1, "partial", "28 of 29"), (FRAMES, "failed", "0 of 29")] {
        for file in &files[..blocked] {
            if file.is_file() {
                std::fs::remove_file(file).expect("remove");
                std::fs::create_dir(file).expect("block");
            }
        }
        let ended = editor.run(&["export-frames", "--output-dir", out.arg()]);
        assert_eq!(ended.status.code(), Some(1), "{state}: {ended:?}");
        let report: Value = serde_json::from_slice(&ended.stdout).expect("report on stdout");
        assert_eq!(report["state"], state);
        let message = String::from_utf8_lossy(&ended.stderr).into_owned();
        assert!(
            message.contains(&format!("{landed} files landed")),
            "{message}"
        );
        let followed = editor.run(&["export-status", "--output-dir", out.arg(), "--follow"]);
        assert_eq!(followed.status.code(), Some(1), "{state}: {followed:?}");
        // Looking at it is not a failure of its own.
        let looked = editor.json(&["export-status", "--output-dir", out.arg()]);
        assert_eq!(looked["state"], state);
    }

    let blocked = out.0.join("deck.pdf");
    std::fs::create_dir(&blocked).expect("block");
    let deck = blocked.to_str().expect("UTF-8");
    let failed = editor.run(&["export-deck", "--output", deck, "--format", "pdf"]);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    let message = String::from_utf8_lossy(&failed.stderr).into_owned();
    assert!(message.contains("0 of 1 files landed"), "{message}");
}

/// A client gives up after `--wait`, a second one is killed, and a third
/// attaches and sees the one export through.
fn abandon_and_reattach(wait: &str) {
    let editor = Editor::start();
    let held = TempDir::new(&format!("held-{wait}"));
    let out = TempDir::new(&format!("abandoned-{wait}"));
    let pipe = hold_the_server(&editor, &held.0);
    let id = format!("exp-abandoned-{wait}");

    let export = [
        "export-frames",
        "--output-dir",
        out.arg(),
        "--export-id",
        &id,
        "--wait",
        wait,
    ];
    let gave_up = editor.run(&export);
    assert_eq!(gave_up.status.code(), Some(1));
    let message = String::from_utf8_lossy(&gave_up.stderr).into_owned();
    for part in [
        "server state unknown",
        "may still be running",
        out.arg(),
        &id,
    ] {
        assert!(message.contains(part), "{part:?} missing in {message}");
    }
    assert!(!message.contains("failed"), "{message}");

    // The retry joins the same export; killing it changes nothing either.
    let mut client = editor.command(&export[..5]).spawn().expect("de runs");
    std::thread::sleep(Duration::from_millis(300));
    client.kill().expect("kill");
    client.wait().expect("reaped");

    let status = editor.json(&["export-status", &id]);
    assert_eq!(status["state"], "running");
    assert_eq!(status["pending"].as_array().map(Vec::len), Some(FRAMES));
    assert!(status.get("manifest").is_none());

    release(&pipe);
    let reply = editor.json(&["export-status", "--output-dir", out.arg(), "--follow"]);
    assert_eq!(
        (&reply["exportId"], &reply["state"]),
        (&json!(id), &json!("complete"))
    );
    assert_eq!(images(&out.0), FRAMES);
    let journal = std::fs::read_to_string(out.0.join(format!(".de-export/{id}.jsonl")));
    let outcomes = journal.expect("journal").matches(r#"{"output":{"#).count();
    assert_eq!(outcomes, FRAMES, "every frame was exported once");
}

#[test]
fn a_client_that_gives_up_or_dies_can_reattach() {
    abandon_and_reattach("1");
}

/// The issue's own case in real time: past the 60 s one read allows.
#[test]
#[ignore = "takes over a minute, run by hand"]
fn an_export_longer_than_sixty_seconds_is_waited_for() {
    let editor = Editor::start();
    let held = TempDir::new("held-long");
    let out = TempDir::new("long");
    let pipe = hold_the_server(&editor, &held.0);
    let started = Instant::now();
    let client = editor
        .command(&["export-frames", "--output-dir", out.arg()])
        .spawn()
        .expect("de runs");
    std::thread::sleep(Duration::from_secs(65));
    release(&pipe);
    let output = client.wait_with_output().expect("de ends");
    assert!(started.elapsed() > Duration::from_secs(60));
    assert!(output.status.success(), "{output:?}");
    let reply: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(reply["state"], "complete");
    assert_eq!(images(&out.0), FRAMES);
}
