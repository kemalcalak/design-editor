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

const INSTANCES_TOO_DEEP: &str = "component instances would nest deeper than 128 levels";

/// Frames `f1` … `f127` with two leaves and an instance of a three-level
/// master in the last, and a master of ninety levels.
fn full_document() -> String {
    let nested = |prefix: &str, depth: usize, content: serde_json::Value| {
        (1..=depth).rev().fold(content, |content, level| {
            serde_json::json!([{
                "type": "frame", "id": format!("{prefix}{level}"),
                "width": 100, "height": 100, "children": content
            }])
        })
    };
    let last = serde_json::json!([
        {"type": "rectangle", "id": "a", "width": 9, "height": 9},
        {"type": "rectangle", "id": "b", "x": 5, "width": 9, "height": 9},
    ]);
    let mut roots = Vec::new();
    for (prefix, depth, content) in [
        ("f", MAX_NODE_DEPTH - 1, last),
        ("m", 3, serde_json::json!([])),
        ("t", 90, serde_json::json!([])),
        (
            "p",
            100,
            serde_json::json!([{"type": "ref", "id": "i", "ref": "m1"}]),
        ),
    ] {
        let mut root = nested(prefix, depth, content)[0].take();
        if matches!(prefix, "m" | "t") {
            root["reusable"] = true.into();
        }
        roots.push(root);
    }
    serde_json::json!({"version": "1.0.0", "children": roots}).to_string()
}

/// The writes that build their nodes while they run (#511).
#[test]
fn every_write_names_the_limit_and_changes_nothing() {
    on_mode_stack(|| {
        let doc = TempDoc::new("writes", &full_document());
        let mut state = load_editor_state(&doc.0).expect("opens");
        let last = format!("f{}", MAX_NODE_DEPTH - 1);
        let svg = r#"<svg viewBox="0 0 9 9"><rect width="4" height="4"/></svg>"#;
        let screen = serde_json::json!({
            "type": "frame", "id": "s", "children": [{"type": "ref", "id": "si", "ref": "t1"}]
        });
        let tall_screen = (0..50).fold(screen, |content, level| {
            serde_json::json!({"type": "frame", "id": format!("s{level}"), "children": [content]})
        });
        let mut component = tall_screen.clone();
        component["reusable"] = true.into();
        let tree = serde_json::json!({"type": "frame", "id": "own", "children": [
            {"type": "frame", "id": "own2"}]});
        let calls = [
            (
                "import_svg",
                serde_json::json!({"svg": svg, "parent": last}),
                TOO_DEEP,
            ),
            (
                "boolean_op",
                serde_json::json!({"nodeIds": ["a", "b"], "operation": "union"}),
                TOO_DEEP,
            ),
            (
                "instantiate_component",
                serde_json::json!({"componentId": "t1", "parent": "f100"}),
                INSTANCES_TOO_DEEP,
            ),
            (
                "swap_instance",
                serde_json::json!({"nodeId": "i", "componentId": "t1"}),
                INSTANCES_TOO_DEEP,
            ),
            (
                "upsert_screen",
                serde_json::json!({"key": "s", "node_json": tall_screen.to_string()}),
                INSTANCES_TOO_DEEP,
            ),
            (
                "upsert_component",
                serde_json::json!({"key": "c", "name": "C", "node_json": component.to_string()}),
                INSTANCES_TOO_DEEP,
            ),
            (
                "insert_node",
                serde_json::json!({"parent": last, "data": tree}),
                TOO_DEEP,
            ),
            (
                "batch_design",
                serde_json::json!({"operations":
                    format!("k=K(\"shadcn-ui/shadcn-btn-primary\", \"{last}\")")}),
                INSTANCES_TOO_DEEP,
            ),
        ];
        let file = std::fs::read_to_string(&doc.0).expect("read");
        for (name, arguments, reason) in calls {
            let (before, revision) = (state.doc.clone(), state.document_revision());
            let line = serde_json::json!({
                "jsonrpc": "2.0", "id": 7, "method": "tools/call",
                "params": {"name": name, "arguments": arguments},
            });
            let reply = process_message(&mut state, &doc.0, &line.to_string())
                .expect("dispatch")
                .expect("reply");
            assert!(reply.contains(reason), "{name}: {reply}");
            // A batch answers with what happened to its lines.
            let refused = [r#""isError":true"#, r#"\"applied\":false"#];
            assert!(
                refused.iter().any(|sign| reply.contains(sign)),
                "{name}: {reply}"
            );
            assert_eq!(state.doc, before, "{name}");
            assert_eq!(state.document_revision(), revision, "{name}");
            assert_eq!(
                std::fs::read_to_string(&doc.0).expect("read"),
                file,
                "{name}"
            );
        }
        // Any other refusal of the same commands keeps its own answer.
        let line = serde_json::json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": {"name": "import_svg", "arguments": {"svg": svg, "parent": "nope"}},
        });
        let reply = process_message(&mut state, &doc.0, &line.to_string())
            .expect("dispatch")
            .expect("reply");
        assert!(reply.contains(r#""isError":true"#), "{reply}");
        assert!(!reply.contains("deeper than"), "{reply}");
    });
}

/// A file from before the check opens, is named, and can be worked on.
#[test]
fn a_file_with_cut_instances_opens_and_lint_names_them() {
    on_mode_stack(|| {
        let source = full_document().replacen(r#""ref":"m1""#, r#""ref":"t1""#, 1);
        let doc = TempDoc::new("cut", &source);
        let loaded =
            crate::doc_io::load_editor_state_with_report(&doc.0, de_editor_core::Locale::EnUs)
                .expect("opens");
        assert_eq!(loaded.report.cut_instances, ["i"]);
        let mut state = loaded.state;
        let line = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"lint_document","arguments":{}}}"#;
        let reply = process_message(&mut state, &doc.0, line)
            .expect("dispatch")
            .expect("reply");
        assert!(reply.contains("instances-too-deep"), "{reply}");
    });
}

/// A batch line that replaces the empty starter frame counts for the lines
/// after it.
#[test]
fn a_batch_that_replaces_the_starter_frame_is_judged_to_its_end() {
    on_mode_stack(|| {
        let nested = |prefix: &str, depth: usize, content: serde_json::Value| {
            (1..=depth).rev().fold(content, |content, level| {
                serde_json::json!([{
                    "type": "frame", "id": format!("{prefix}{level}"),
                    "width": 9, "height": 9, "children": content
                }])
            })
        };
        let mut roots = vec![serde_json::json!({
            "type": "frame", "id": "root-frame", "name": "Frame", "width": 9, "height": 9,
            "children": []
        })];
        for (prefix, depth) in [("m", 40), ("tall", 50), ("small", 2)] {
            let mut root = nested(prefix, depth, serde_json::json!([]))[0].take();
            root["reusable"] = true.into();
            roots.push(root);
        }
        let source = serde_json::json!({"version": "1.0.0", "children": roots}).to_string();
        let doc = TempDoc::new("starter", &source);
        let mut state = load_editor_state(&doc.0).expect("opens");
        let deep = nested(
            "deep",
            50,
            serde_json::json!([{"type": "ref", "ref": "m1"}]),
        );
        let lines = [
            // Not only inserts, which would go in as one.
            r#"U("small1", {"name":"Small"})"#.to_string(),
            r#"a=I("m40", {"type":"ref","ref":"small1"})"#.to_string(),
            format!("b=I(null, {})", deep[0]),
            r#"c=I("m40", {"type":"ref","ref":"tall1"})"#.to_string(),
        ];
        let run = |state: &mut EditorState, lines: &[String]| {
            let line = serde_json::json!({
                "jsonrpc": "2.0", "id": 7, "method": "tools/call",
                "params": {"name": "batch_design", "arguments": {"operations": lines.join("\n")}},
            });
            process_message(state, &doc.0, &line.to_string())
                .expect("dispatch")
                .expect("reply")
        };
        let before = state.doc.clone();
        let reply = run(&mut state, &lines);
        assert!(reply.contains(INSTANCES_TOO_DEEP), "{reply}");
        assert_eq!(state.doc, before);
        // It is the last line that does not fit.
        let reply = run(&mut state, &lines[..3]);
        assert!(!reply.contains("deeper than"), "{reply}");
        assert_eq!(state.doc.children.len(), 4, "the starter was replaced");
    });
}

/// Every way MCP puts content into a slot (#376): 40 levels down in the
/// component, `tall` does not fit there and `small` does.
#[test]
fn slot_content_counts_from_where_the_slot_is() {
    on_mode_stack(|| {
        let nested = |prefix: &str, depth: usize| {
            let none = serde_json::json!([]);
            let mut root = (1..=depth).rev().fold(none, |content, level| {
                serde_json::json!([{
                    "type": "frame", "id": format!("{prefix}{level}"),
                    "width": 9, "height": 9, "children": content
                }])
            })[0]
                .take();
            root["reusable"] = true.into();
            root
        };
        let mut card = nested("card", 40);
        card["componentProperties"] = serde_json::json!({"body": {"type": "slot",
            "bind": [{"node": "card40", "field": "children"}]}});
        let source = serde_json::json!({"version": "1.0.0", "children": [
            {"type": "ref", "id": "c", "ref": "card1", "x": 50},
            card, nested("tall", 100), nested("small", 2),
        ]});
        let batch = |line: &str| ("batch_design", serde_json::json!({"operations": line}));
        let calls = |of: &str| {
            let node = format!(r#"{{"type":"ref","ref":"{of}1"}}"#);
            let value: serde_json::Value = serde_json::from_str(&node).expect("node");
            [
                batch(&format!(
                    r#"i=I(null, {{"type":"ref","ref":"card1","x":900,"slots":{{"body":[{node}]}}}})"#
                )),
                batch(&format!(r#"U("c", {{"slots":{{"body":[{node}]}}}})"#)),
                batch(&format!(r#"i=I("c/body", {node})"#)),
                batch(&format!(
                    r#"i=C("c", null, {{"x":900,"slots":{{"body":[{node}]}}}})"#
                )),
                (
                    "update_node",
                    serde_json::json!({"nodeId": "c", "data": {"slots": {"body": [value]}}}),
                ),
                (
                    "upsert_component_property",
                    serde_json::json!({"componentId": "card1", "name": "body",
                        "default": serde_json::json!([value]).to_string()}),
                ),
            ]
        };
        for (of, fits) in [("tall", false), ("small", true)] {
            for (name, arguments) in calls(of) {
                let what = format!("{name} {arguments}");
                let doc = TempDoc::new("slots", &source.to_string());
                let mut state = load_editor_state(&doc.0).expect("opens");
                let (before, undo) = (state.doc.clone(), state.history.past.len());
                let line = serde_json::json!({
                    "jsonrpc": "2.0", "id": 7, "method": "tools/call",
                    "params": {"name": name, "arguments": arguments},
                });
                let reply = process_message(&mut state, &doc.0, &line.to_string())
                    .expect("dispatch")
                    .expect("reply");
                assert_eq!(!reply.contains(INSTANCES_TOO_DEEP), fits, "{what}: {reply}");
                assert_eq!(state.doc != before, fits, "{what}: {reply}");
                let steps = state.history.past.len() - undo;
                assert_eq!(steps, usize::from(fits), "{what}");
            }
        }
    });
}
