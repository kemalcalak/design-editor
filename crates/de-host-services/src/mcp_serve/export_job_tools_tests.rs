//! `exportId`, `wait` and `get_export_status` over JSON-RPC (#280).

use serde_json::{json, Value};

use super::*;

fn state() -> de_editor_core::EditorState {
    let frame = |i: usize| {
        json!({"type": "frame", "id": format!("f{i}"), "name": format!("Frame {i}"),
               "x": i * 60, "y": 0, "width": 40, "height": 30,
               "fill": [{"type": "solid", "color": "#3366cc"}]})
    };
    let doc = json!({"version": "1.0.0", "children": (0..3).map(frame).collect::<Vec<_>>()});
    let doc = jian_ops_schema::load_str(&doc.to_string()).expect("fixture");
    de_editor_core::EditorState::from_document(doc.value)
}

fn call(tool: &str, arguments: Value) -> Value {
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                      "params": {"name": tool, "arguments": arguments}})
    .to_string();
    let reply =
        crate::mcp_serve::process_message_with_applier(&mut state(), &line, |_, _, _| false)
            .expect("dispatch")
            .expect("reply");
    let reply: Value = serde_json::from_str(&reply).expect("JSON");
    let text = reply["result"]["content"][0]["text"]
        .as_str()
        .expect("text");
    serde_json::from_str(text).unwrap_or_else(|_| json!({ "error": text }))
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("de-export-tools-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn a_plain_call_answers_as_before_and_names_its_job() {
    let dir = temp_dir("plain");
    let reply = call("export_frames", json!({"outputDir": dir}));
    assert_eq!(reply["directory"], json!(dir));
    assert_eq!(reply["format"], "png");
    assert_eq!(reply["attempted"], 3);
    assert_eq!(reply["written"].as_array().map(Vec::len), Some(3));
    assert_eq!(reply["failed"], json!([]));
    assert_eq!(reply["state"], "complete");
    assert!(PathBuf::from(reply["manifest"].as_str().expect("manifest")).is_file());

    // A client that never got that reply finds the export by its folder.
    let status = call("get_export_status", json!({"location": dir}));
    assert_eq!(status["exportId"], reply["exportId"]);
    assert_eq!(status["result"]["written"], reply["written"]);

    let deck = dir.join("deck.pptx");
    let reply = call("export_deck", json!({"format": "pptx", "outputPath": deck}));
    assert_eq!(reply["path"], json!(deck));
    assert_eq!(
        (&reply["slides"], &reply["state"]),
        (&json!(3), &json!("complete"))
    );

    // HyperFrames' output is a folder, also when it is named by a dot: its
    // records go inside, not beside it.
    let video = dir.join("video");
    let arguments = json!({"format": "hyperframes", "outputPath": video.join(".")});
    let reply = call("export_deck", arguments);
    assert_eq!(reply["state"], "complete", "{reply}");
    let manifest = PathBuf::from(reply["manifest"].as_str().expect("manifest"));
    assert!(
        manifest.starts_with(video.join(".de-export")),
        "{manifest:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_call_that_does_not_wait_is_followed_by_status() {
    let dir = temp_dir("detached");
    let id = format!("exp-detached-{}", std::process::id());
    let arguments = json!({"outputDir": dir, "exportId": id, "wait": false});
    let started = call("export_frames", arguments);
    assert_eq!(started["exportId"], json!(id));
    assert_eq!(started["counts"]["expected"], 3);
    ExportJobs::global().wait(&id).expect("ends");
    let status = call(
        "get_export_status",
        json!({"exportId": id, "cursor": 0, "limit": 2}),
    );
    assert_eq!(status["state"], "complete");
    assert_eq!(status["outputs"].as_array().map(Vec::len), Some(2));
    assert_eq!(status["hasMore"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_arguments_are_refused() {
    let dir = temp_dir("refused");
    for (tool, arguments, word) in [
        (
            "export_frames",
            json!({"outputDir": dir, "wait": "maybe"}),
            "wait must be",
        ),
        (
            "export_frames",
            json!({"outputDir": dir, "exportId": "../x"}),
            "exportId",
        ),
        ("get_export_status", json!({}), "exportId or location"),
        (
            "get_export_status",
            json!({"exportId": "nope"}),
            "does not know",
        ),
        (
            "get_export_status",
            json!({"location": dir, "cursor": "x"}),
            "whole number",
        ),
    ] {
        let reply = call(tool, arguments);
        let error = reply["error"].as_str().unwrap_or_default();
        assert!(error.contains(word), "{tool}: {reply}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The files hold the format that was asked for, not just its name (#522).
#[test]
fn every_accepted_frame_format_writes_that_format() {
    let formats: [(&str, &[u8]); 4] = [
        ("png", b"\x89PNG\r\n\x1a\n"),
        ("jpeg", b"\xFF\xD8\xFF"),
        ("jpg", b"\xFF\xD8\xFF"),
        ("svg", b"<"),
    ];
    for (format, magic) in formats {
        let dir = temp_dir(&format!("format-{format}"));
        let reply = call("export_frames", json!({"outputDir": dir, "format": format}));
        assert_eq!(reply["failed"], json!([]), "{format}: {reply}");
        let written = reply["written"].as_array().expect("written");
        assert_eq!(written.len(), 3, "{format}: {reply}");
        for file in written {
            let file = file.as_str().expect("file name");
            assert!(file.ends_with(&format!(".{format}")), "{file}");
            let bytes = std::fs::read(dir.join(file)).expect("file");
            assert!(bytes.starts_with(magic), "{file} is not {format}");
            if format == "svg" {
                assert!(String::from_utf8_lossy(&bytes).contains("<svg"), "{file}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Skia only encodes WebP when it is built with that feature. Without it the
/// frames fail with the encoder's error; a `.webp` never holds another format.
#[test]
fn a_webp_file_is_webp_or_not_written() {
    let dir = temp_dir("format-webp");
    let reply = call("export_frames", json!({"outputDir": dir, "format": "webp"}));
    let written = reply["written"].as_array().expect("written");
    let failed = reply["failed"].as_array().expect("failed");
    assert_eq!(written.len() + failed.len(), 3, "{reply}");
    for file in written {
        let bytes = std::fs::read(dir.join(file.as_str().expect("file name"))).expect("file");
        assert!(bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP");
    }
    for frame in failed {
        assert_eq!(frame["error"], "encode WEBP failed");
        assert!(!dir
            .join(frame["file"].as_str().expect("file name"))
            .exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}
