//! A `filePath` naming the open document runs on the live canvas, not on its
//! file (#480), through a real connection and its permission gate.

use super::tests::fresh_mcp_server;
use super::*;

const SAVED: &str = r#"{"version":"1.0.0","children":[
  {"type":"frame","id":"saved","name":"Saved","x":0,"y":0,"width":100,"height":100}
]}"#;

/// The live document: the saved frame plus an unsaved one.
fn live_state(ask: bool) -> EditorState {
    let doc = jian_ops_schema::load_str(
        r#"{"version":"1.0.0","children":[
          {"type":"frame","id":"saved","name":"Saved","x":0,"y":0,"width":100,"height":100},
          {"type":"frame","id":"unsaved","name":"Unsaved","x":200,"y":0,"width":100,"height":100}
        ]}"#,
    )
    .unwrap()
    .value;
    let mut state = EditorState::from_document(doc);
    state
        .editor_ui
        .agent_settings
        .confirm_destructive_agent_actions = ask;
    state
}

struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("de-mcp-live-path-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        Self(dir)
    }

    fn file(&self, name: &str) -> std::path::PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, SAVED).expect("saved document");
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn execute_on(path: &std::path::Path, script: &str) -> String {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": "execute", "arguments": {
            "script": script,
            "filePath": path.to_string_lossy(),
        }},
    })
    .to_string()
}

fn ids(state: &EditorState) -> Vec<String> {
    state
        .active_children()
        .iter()
        .map(|node| de_editor_core::PenNodeExt::id_str(node).to_string())
        .collect()
}

/// Serve `line` while this thread pumps the UI of `live`, open from `open`.
/// A permission prompt is allowed; returns the reply and whether one opened.
fn serve(line: String, live: &mut EditorState, open: &std::path::Path) -> (String, bool) {
    let (req_tx, req_rx) = mpsc::channel();
    let (stop_tx, _stop_rx) = mpsc::channel();
    let mut server = fresh_mcp_server(req_rx, stop_tx);
    server.note_editor(live);
    server.set_document_path(Some(open));
    let shared = Arc::clone(server.ui_side.shared());
    let client = thread::spawn(move || {
        let wake_ui: UiWake = Arc::new(|| {});
        connection::serve_stateful(&line, &req_tx, &shared, &wake_ui)
    });
    let mut asked = false;
    let deadline = Instant::now() + Duration::from_secs(30);
    while !client.is_finished() && Instant::now() < deadline {
        server.pump(live);
        if live.chat.permission_prompt.is_some() {
            asked = true;
            live.answer_agent_permission(true);
        }
        thread::sleep(Duration::from_millis(1));
    }
    (client.join().expect("client").expect("reply"), asked)
}

#[test]
fn a_write_naming_the_open_document_edits_the_canvas_not_the_file() {
    let scratch = Scratch::new("write");
    let open = scratch.file("open.de");
    let mut live = live_state(false);
    let (reply, _) = serve(execute_on(&open, "Delete('saved')"), &mut live, &open);
    assert!(!reply.contains(r#""isError":true"#), "{reply}");
    assert_eq!(ids(&live), ["unsaved"]);
    assert_eq!(std::fs::read_to_string(&open).unwrap(), SAVED);
}

#[test]
fn a_read_naming_the_open_document_sees_unsaved_edits() {
    let scratch = Scratch::new("read");
    let open = scratch.file("open.de");
    // Another spelling of the same file.
    let spelled = scratch.0.join(".").join("open.de");
    let mut live = live_state(false);
    let (reply, _) = serve(
        execute_on(&spelled, "Print(Get('unsaved').name)"),
        &mut live,
        &open,
    );
    assert!(!reply.contains(r#""isError":true"#), "{reply}");
    assert!(reply.contains("Unsaved"), "{reply}");
}

#[test]
fn a_document_whose_file_is_gone_is_still_the_open_one() {
    let scratch = Scratch::new("gone");
    let open = scratch.0.join("gone.de");
    let mut live = live_state(false);
    let (reply, _) = serve(execute_on(&open, "Delete('saved')"), &mut live, &open);
    assert!(!reply.contains(r#""isError":true"#), "{reply}");
    assert_eq!(ids(&live), ["unsaved"]);
    assert!(!open.exists(), "no file is written behind the editor");
}

#[test]
fn another_file_still_goes_to_disk() {
    let scratch = Scratch::new("other");
    let open = scratch.file("open.de");
    let other = scratch.file("other.de");
    let mut live = live_state(false);
    let (reply, _) = serve(execute_on(&other, "Delete('saved')"), &mut live, &open);
    assert!(!reply.contains(r#""isError":true"#), "{reply}");
    assert_eq!(ids(&live), ["saved", "unsaved"]);
    assert!(!std::fs::read_to_string(&other).unwrap().contains("Saved"));
    assert_eq!(std::fs::read_to_string(&open).unwrap(), SAVED);
}

/// The gate judges the call on the document it runs on: a dry run on the
/// canvas knows `unsaved`, and a script that deletes nothing asks nothing.
#[test]
fn the_gate_judges_the_open_documents_path_on_the_canvas() {
    let scratch = Scratch::new("gate");
    let open = scratch.file("open.de");
    let mut live = live_state(true);
    let (reply, asked) = serve(execute_on(&open, "Get('unsaved')"), &mut live, &open);
    assert!(!asked, "a read-only script asks nothing: {reply}");
    let (reply, asked) = serve(execute_on(&open, "Delete('unsaved')"), &mut live, &open);
    assert!(asked);
    assert!(!reply.contains(r#""isError":true"#), "{reply}");
    assert_eq!(ids(&live), ["saved"]);
}
