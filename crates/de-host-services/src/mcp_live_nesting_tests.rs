//! The deepest accepted document (#464) through what the live editor does
//! with it: scene builds, undo and redo, MCP writes over a connection, and a
//! save. Enough boards that the copies, compares and captures of a large
//! document go to their workers, on the stacks those threads really have.

use super::tests::fresh_mcp_server;
use super::*;
use de_editor_core::nesting_depth::{document_depth, DOCUMENT_STACK_BYTES, MAX_NODE_DEPTH};
use de_pen_loader::SceneBuildCache;

/// The UI thread is the process main thread, 8 MiB in a release. A debug
/// build clones a level in five times the stack, so it gets a worker's.
const UI_STACK: usize = if cfg!(debug_assertions) {
    DOCUMENT_STACK_BYTES
} else {
    8 * 1024 * 1024
};

/// Past the thresholds of `document_copy` (64) and `root_diff` (256).
const BOARDS: usize = 300;

/// Every tenth board nests to the limit, the others hold one node.
fn document() -> String {
    let boards: Vec<String> = (0..BOARDS)
        .map(|board| {
            let depth = if board % 10 == 0 { MAX_NODE_DEPTH } else { 2 };
            let open: String = (1..=depth)
                .map(|level| {
                    format!(
                        r#"{{"type":"frame","id":"b{board}-{level}","name":"L{level}","x":{},"y":0,"width":100,"height":100,"children":["#,
                        if level == 1 { board * 200 } else { 0 }
                    )
                })
                .collect();
            format!("{open}{}", "]}".repeat(depth))
        })
        .collect();
    format!(r#"{{"version":"1.0.0","children":[{}]}}"#, boards.join(","))
}

fn on_ui_stack(test: impl FnOnce() + Send + 'static) {
    thread::Builder::new()
        .stack_size(UI_STACK)
        .spawn(test)
        .expect("spawn")
        .join()
        .expect("must not overflow the stack");
}

/// One call on a connection thread while this one pumps the UI.
fn call(
    server: &mut McpLiveServer,
    live: &mut EditorState,
    requests: &Sender<UiRequest>,
    name: &str,
    arguments: serde_json::Value,
) -> String {
    let line = serde_json::json!({
        "jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": {"name": name, "arguments": arguments},
    })
    .to_string();
    let requests = requests.clone();
    let shared = Arc::clone(server.ui_side.shared());
    let client = thread::Builder::new()
        .stack_size(LIVE_CONN_STACK_SIZE)
        .spawn(move || {
            let wake_ui: UiWake = Arc::new(|| {});
            connection::serve_stateful(&line, &requests, &shared, &wake_ui)
        })
        .expect("spawn");
    let deadline = Instant::now() + Duration::from_secs(120);
    while !client.is_finished() && Instant::now() < deadline {
        server.pump(live);
        thread::sleep(Duration::from_millis(1));
    }
    client.join().expect("connection").expect("reply")
}

fn insert(parent: String) -> serde_json::Value {
    serde_json::json!({
        "parent": parent,
        "data": {"type": "frame", "name": "New", "width": 9, "height": 9},
    })
}

#[test]
fn the_deepest_document_survives_a_live_session() {
    on_ui_stack(|| {
        let loaded = de_pen_loader::load_canonical(&document()).expect("at the limit");
        let mut live = EditorState::from_opened_document(loaded.value);
        live.editor_ui
            .agent_settings
            .confirm_destructive_agent_actions = false;
        let mut cache = SceneBuildCache::new();
        let mut scene = de_pen_loader::editor_state_to_layout_scene(&live);
        cache.refresh(&live, &mut scene);

        let (requests, req_rx) = mpsc::channel();
        let (stop_tx, _stop_rx) = mpsc::channel();
        let mut server = fresh_mcp_server(req_rx, stop_tx);
        server.note_editor(&live);

        // A write into a full board, then one that has no level left.
        let before = live.doc.clone();
        let reply = call(
            &mut server,
            &mut live,
            &requests,
            "insert_node",
            insert(format!("b0-{}", MAX_NODE_DEPTH - 1)),
        );
        assert!(!reply.contains(r#""isError":true"#), "{reply}");
        assert_ne!(live.doc, before);
        cache.refresh(&live, &mut scene);
        let written = live.doc.clone();
        let revision = live.document_revision();
        let reply = call(
            &mut server,
            &mut live,
            &requests,
            "insert_node",
            insert(format!("b0-{MAX_NODE_DEPTH}")),
        );
        assert!(
            reply.contains("document nests deeper than 128 levels"),
            "{reply}"
        );
        assert_eq!(live.document_revision(), revision);
        // Any other refusal keeps its own answer.
        let reply = call(
            &mut server,
            &mut live,
            &requests,
            "insert_node",
            insert("nope".into()),
        );
        assert!(reply.contains(r#""isError":true"#), "{reply}");
        assert!(!reply.contains("nests deeper"), "{reply}");

        // A script is one run of writes, simulated and applied as a batch.
        let script = |parent: String| {
            serde_json::json!({"script": format!(
                "const a = Insert('{parent}', {{type:'frame',name:'A',width:9,height:9}}); Insert(a, {{type:'frame',name:'B',width:9,height:9}})"
            )})
        };
        let reply = call(
            &mut server,
            &mut live,
            &requests,
            "execute",
            script("b10-1".into()),
        );
        assert!(!reply.contains(r#""isError":true"#), "{reply}");
        assert_ne!(live.doc, written);
        let scripted = live.doc.clone();
        let reply = call(
            &mut server,
            &mut live,
            &requests,
            "execute",
            script(format!("b10-{}", MAX_NODE_DEPTH - 1)),
        );
        assert_eq!(live.doc, scripted, "{reply}");
        assert!(reply.contains("nests deeper"), "{reply}");
        assert_eq!(document_depth(&live.doc), MAX_NODE_DEPTH);

        // An edit on the canvas, back and forth.
        live.commit_history();
        live.active_children_mut().rotate_left(1);
        let edited = live.doc.clone();
        cache.refresh(&live, &mut scene);
        assert!(live.undo());
        cache.refresh(&live, &mut scene);
        assert_eq!(live.doc, scripted);
        assert!(live.redo());
        cache.refresh(&live, &mut scene);
        assert_eq!(live.doc, edited);

        // Save from the shared capture, on a worker like the desktop's.
        let path = std::env::temp_dir().join(format!("de-live-nesting-{}.de", std::process::id()));
        let snapshot = crate::doc_io::CanonicalSaveSnapshot::capture(&live);
        let target = path.clone();
        thread::spawn(move || crate::doc_io::save_snapshot_to_path(&snapshot, &target))
            .join()
            .expect("the save worker's stack holds")
            .expect("saved");
        let again = crate::doc_io::load_editor_state(&path, de_editor_core::Locale::EnUs);
        let _ = std::fs::remove_file(&path);
        assert_eq!(again.expect("opens again").doc.children, live.doc.children);
    });
}
