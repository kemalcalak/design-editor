//! The nesting limit over MCP and file open (#464), on the stack a server
//! mode runs on.

use super::*;
use crate::cli_modes::on_mode_stack;
use crate::doc_io::DocIoError;
use de_editor_core::nesting_depth::{NestingDepthError, MAX_NODE_DEPTH};

const TOO_DEEP: &str = "document nests deeper than 128 levels";

fn frames(depth: usize) -> String {
    let open: String = (1..=depth)
        .map(|i| {
            format!(
                r#"{{"type":"frame","id":"f{i}","name":"F{i}","width":100,"height":100,"children":["#
            )
        })
        .collect();
    format!(
        r#"{{"version":"1.0.0","children":[{open}{}]}}"#,
        "]}".repeat(depth)
    )
}

struct TempDoc(PathBuf);

impl TempDoc {
    fn new(name: &str, source: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("de-nesting-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("doc.de");
        std::fs::write(&path, source).expect("fixture");
        Self(path)
    }
}

impl Drop for TempDoc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().expect("dir"));
    }
}

fn insert_under(parent: &str, data: &str, file: Option<&Path>) -> String {
    let mut arguments = serde_json::json!({
        "parent": parent,
        "data": serde_json::from_str::<serde_json::Value>(data).expect("node"),
    });
    if let Some(file) = file {
        arguments["filePath"] = file.to_string_lossy().into();
    }
    serde_json::json!({
        "jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": {"name": "insert_node", "arguments": arguments},
    })
    .to_string()
}

const LEAF: &str = r#"{"type":"rectangle","name":"Leaf","width":10,"height":10}"#;

#[test]
fn opening_a_deeper_file_reports_the_limit() {
    on_mode_stack(|| {
        let doc = TempDoc::new("open", &frames(5_000));
        let error = crate::doc_io::load_editor_state(&doc.0, de_editor_core::Locale::EnUs)
            .expect_err("refused");
        assert_eq!(error, DocIoError::TooDeep(NestingDepthError));
        assert_eq!(error.to_string(), TOO_DEEP);
        let error = load_editor_state(&doc.0).expect_err("refused");
        assert!(error.to_string().contains(TOO_DEEP), "{error}");
    });
}

#[test]
fn a_file_backed_write_stops_at_the_limit_and_the_file_still_opens() {
    on_mode_stack(|| {
        let doc = TempDoc::new("write", &frames(MAX_NODE_DEPTH - 1));
        let mut state = load_editor_state(&doc.0).expect("opens");
        let deepest = format!("f{}", MAX_NODE_DEPTH - 1);
        let nested =
            format!(r#"{{"type":"frame","name":"In","width":9,"height":9,"children":[{LEAF}]}}"#);

        let before = std::fs::read_to_string(&doc.0).expect("read");
        let reply = process_message(&mut state, &doc.0, &insert_under(&deepest, &nested, None))
            .expect("dispatch")
            .expect("reply");
        assert!(reply.contains(TOO_DEEP), "{reply}");
        assert!(reply.contains(r#""isError":true"#), "{reply}");
        assert!(reply.contains(r#""id":7"#), "{reply}");
        assert_eq!(std::fs::read_to_string(&doc.0).expect("read"), before);

        let reply = process_message(&mut state, &doc.0, &insert_under(&deepest, LEAF, None))
            .expect("dispatch")
            .expect("reply");
        assert!(mcp_response_succeeded(&reply), "{reply}");
        load_editor_state(&doc.0).expect("a full document opens again");

        // The same limit for a call that names another file.
        let other = TempDoc::new("other", &frames(MAX_NODE_DEPTH));
        let line = insert_under(&format!("f{MAX_NODE_DEPTH}"), LEAF, Some(&other.0));
        let reply = process_message(&mut state, &doc.0, &line)
            .expect("dispatch")
            .expect("reply");
        assert!(reply.contains(TOO_DEEP), "{reply}");
        load_editor_state(&other.0).expect("untouched");
    });
}
