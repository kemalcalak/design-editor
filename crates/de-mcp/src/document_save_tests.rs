//! Document save tool tests.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::test_fixtures::sample;
use super::{save_document_snapshot_to, McpTool, ToolErrorCode, ToolOutcome};

#[test]
fn save_document_writes_current_pen_document_to_target_path() {
    let mut state = sample();
    state.ui.active_page_index = 3;
    state.editor_ui.preserve_authored_geometry = true;
    let dir = temp_dir("save-document");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let out_path = dir.join("copy.de");

    let tool = save_document_snapshot_to(&state, None);
    let mut args = BTreeMap::new();
    args.insert("filePath".into(), out_path.display().to_string());

    match tool.call(&args) {
        ToolOutcome::Ok(out) => {
            assert_eq!(out.get("ok"), Some(&"true".to_string()));
            assert_eq!(out.get("filePath"), Some(&out_path.display().to_string()));
            let saved: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&out_path).expect("saved document"))
                    .expect("saved document json");
            assert_eq!(saved["version"], state.doc.version);
            assert!(saved["children"].is_array() || saved["pages"].is_array());
            assert_eq!(saved["editorMeta"]["activePageIndex"], 3);
            assert_eq!(saved["editorMeta"]["preserveAuthoredGeometry"], true);
        }
        other => panic!("expected save ok, got {other:?}"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_document_requires_file_path() {
    let tool = save_document_snapshot_to(sample(), None);
    match tool.call(&BTreeMap::new()) {
        ToolOutcome::Err(code, message) => {
            assert_eq!(code, ToolErrorCode::MissingArgument);
            assert!(message.contains("filePath"));
        }
        other => panic!("expected missing argument, got {other:?}"),
    }
}

#[test]
fn save_document_refuses_a_non_document_extension() {
    let dir = temp_dir("save-document-extension");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let tool = save_document_snapshot_to(sample(), None);
    for name in ["copy.op", "copy.pen", "copy"] {
        let out_path = dir.join(name);
        let mut args = BTreeMap::new();
        args.insert("filePath".into(), out_path.display().to_string());
        match tool.call(&args) {
            ToolOutcome::Err(code, message) => {
                assert_eq!(code, ToolErrorCode::InvalidArgument);
                assert!(message.contains(".de"), "{message}");
            }
            other => panic!("expected {name} to be refused, got {other:?}"),
        }
        assert!(!out_path.exists(), "{name} must not be written");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn state_with_image() -> de_editor_core::EditorState {
    let url = format!("data:image/png;base64,{}", "iVBORw0KGgoA".repeat(600));
    let src = format!(
        r#"{{"version":"1.0.0","children":[{{"type":"image","id":"a","width":4,"height":4,"src":"{url}"}}]}}"#
    );
    de_editor_core::EditorState::from_document(
        de_pen_loader::load_canonical(&src).expect("fixture").value,
    )
}

#[test]
fn save_document_writes_the_folder_layout_by_default() {
    let dir = temp_dir("save-document-folder");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let out_path = dir.join("copy.de");
    let tool = save_document_snapshot_to(state_with_image(), None);
    let mut args = BTreeMap::new();
    args.insert("filePath".into(), out_path.display().to_string());

    assert!(matches!(tool.call(&args), ToolOutcome::Ok(_)));

    let saved = std::fs::read_to_string(&out_path).expect("saved");
    assert!(saved.contains("\"src\": \"copy.assets/"), "{saved}");
    assert!(!saved.contains("base64"));
    assert_eq!(
        std::fs::read_dir(dir.join("copy.assets")).unwrap().count(),
        1
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_document_single_file_embeds_images_and_rejects_bad_flags() {
    let dir = temp_dir("save-document-single");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let out_path = dir.join("share.de");
    let tool = save_document_snapshot_to(state_with_image(), None);
    let mut args = BTreeMap::new();
    args.insert("filePath".into(), out_path.display().to_string());
    args.insert("singleFile".into(), "true".into());

    assert!(matches!(tool.call(&args), ToolOutcome::Ok(_)));
    assert!(std::fs::read_to_string(&out_path)
        .unwrap()
        .contains("base64"));
    assert!(!dir.join("share.assets").exists());

    args.insert("singleFile".into(), "1".into());
    assert!(matches!(
        tool.call(&args),
        ToolOutcome::Err(ToolErrorCode::InvalidArgument, _)
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
fn save_single(path: &std::path::Path) -> ToolOutcome {
    let args = BTreeMap::from([
        ("filePath".to_string(), path.display().to_string()),
        ("singleFile".to_string(), "true".to_string()),
    ]);
    save_document_snapshot_to(state_with_image(), None).call(&args)
}

#[cfg(unix)]
#[test]
fn save_document_single_file_writes_through_links() {
    let dir = temp_dir("save-document-single-link");
    let (links, files) = (dir.join("links"), dir.join("files"));
    std::fs::create_dir_all(&links).expect("temp dir");
    std::fs::create_dir_all(&files).expect("temp dir");
    std::fs::write(files.join("old.de"), "old").expect("old file");
    let link = |target: &str, name: &str| {
        std::os::unix::fs::symlink(target, links.join(name)).expect("link");
    };
    link("../files/old.de", "one.de");
    link("one.de", "two.de");
    // `fs::write` creates the file a dangling link names.
    link("../files/new.de", "dangling.de");
    link("loop.de", "loop.de");

    for (name, file) in [("two.de", "old.de"), ("dangling.de", "new.de")] {
        let outcome = save_single(&links.join(name));
        assert!(matches!(outcome, ToolOutcome::Ok(_)), "{name}: {outcome:?}");
        let written = files.join(file).symlink_metadata().expect("written");
        assert!(written.is_file(), "{name}");
        let text = std::fs::read_to_string(files.join(file)).expect("text");
        assert!(text.contains("base64"), "{name}");
        let still = links.join(name).symlink_metadata().expect("link");
        assert!(still.is_symlink(), "{name}");
    }
    assert!(links
        .join("one.de")
        .symlink_metadata()
        .unwrap()
        .is_symlink());
    assert!(matches!(
        save_single(&links.join("loop.de")),
        ToolOutcome::Err(ToolErrorCode::ToolFailed, _)
    ));
    let count = |dir: &std::path::Path| std::fs::read_dir(dir).unwrap().count();
    assert_eq!((count(&links), count(&files)), (4, 2), "no temp files left");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn save_document_single_file_keeps_the_permissions() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = temp_dir("save-document-single-mode");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("share.de");
    let mode = || std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    for wanted in [0o600, 0o666, 0o755] {
        std::fs::write(&path, "old").expect("old file");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(wanted)).expect("mode");
        assert!(matches!(save_single(&path), ToolOutcome::Ok(_)));
        assert_eq!(mode(), wanted, "{wanted:o}");
        assert!(std::fs::read_to_string(&path).unwrap().contains("base64"));
    }

    // A plain write refuses a read-only file; root may write any.
    std::fs::write(&path, "old").expect("old file");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).expect("mode");
    if std::fs::OpenOptions::new().write(true).open(&path).is_err() {
        assert!(matches!(
            save_single(&path),
            ToolOutcome::Err(ToolErrorCode::ToolFailed, _)
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
    }
    assert_eq!(mode(), 0o444);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_document_writes_library_links_relative_to_its_target() {
    let dir = temp_dir("save-document-links");
    let mut state = sample();
    de_pen_loader::rebase_library_links(&mut state, Some(&dir.join("a/doc.de")));
    state
        .editor_ui
        .libraries
        .set_links(vec![de_editor_core::LibraryLink::new("kit.de", None)]);
    std::fs::create_dir_all(dir.join("b")).expect("temp dir");
    let out_path = dir.join("b/copy.de");
    let target = out_path.display().to_string();

    let tool = save_document_snapshot_to(&state, Some(&target));
    let mut args = BTreeMap::new();
    args.insert("filePath".into(), target);
    assert!(matches!(tool.call(&args), ToolOutcome::Ok(_)));
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&out_path).expect("saved document"))
            .expect("saved document json");
    assert_eq!(saved["editorMeta"]["libraries"][0]["path"], "../a/kit.de");

    let _ = std::fs::remove_dir_all(&dir);
}

fn temp_dir(label: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "design-editor-document-save-{label}-{}-{nanos}",
        std::process::id()
    ))
}
