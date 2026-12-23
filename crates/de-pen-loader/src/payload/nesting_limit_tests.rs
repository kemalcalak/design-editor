//! The nesting limit at the loader (#464): the deepest accepted document
//! runs its whole life on the 64 MiB stack a server mode has, and a deeper
//! one is refused before anything recurses into it.

use super::*;
use de_editor_core::nesting_depth::{document_depth, NestingDepthError, MAX_NODE_DEPTH};
use de_editor_core::EditorState;

/// `de_host_services::cli_modes::MODE_STACK_BYTES` (that crate depends on
/// this one).
const MODE_STACK_BYTES: usize = 64 * 1024 * 1024;

fn frames(depth: usize, paged: bool, editor_meta: &str) -> String {
    let mut src = String::from(r#"{"version":"1.0.0","#);
    src.push_str(editor_meta);
    src.push_str(if paged {
        r#""children":[],"pages":[{"id":"p","name":"Page","children":["#
    } else {
        r#""children":["#
    });
    for i in 0..depth {
        src.push_str(&format!(
            r##"{{"type":"frame","id":"nest-{i}","name":"Layer {i}","x":8,"y":6,"width":400,"height":220,"layout":"vertical","fill":[{{"type":"solid","color":"#ffffff20"}}],"stroke":{{"thickness":1,"fill":[{{"type":"solid","color":"#0088ff"}}]}},"children":["##
        ));
    }
    src.push_str(&"]}".repeat(depth));
    src.push_str(if paged { "]}]}" } else { "]}" });
    src
}

const PRESERVE: &str = r#""editorMeta":{"preserveAuthoredGeometry":true},"#;

fn on_stack<T: Send + 'static>(bytes: usize, test: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(bytes)
        .spawn(test)
        .expect("spawn")
        .join()
        .expect("must not overflow the stack")
}

fn assert_too_deep(src: &str) {
    let error = match load_canonical(src) {
        Ok(_) => panic!("must be refused"),
        Err(error) => error,
    };
    assert!(
        matches!(error, DocumentLoadError::TooDeep(NestingDepthError)),
        "{error}"
    );
    assert_eq!(error.to_string(), "document nests deeper than 128 levels");
}

#[test]
fn the_deepest_document_lives_on_the_mode_stack() {
    on_stack(MODE_STACK_BYTES, || {
        for (paged, meta) in [(false, ""), (true, ""), (false, PRESERVE)] {
            let src = frames(MAX_NODE_DEPTH, paged, meta);
            let loaded = load_canonical(&src).expect("at the limit");
            assert_eq!(document_depth(&loaded.value), MAX_NODE_DEPTH);
            let state = EditorState::from_opened_document(loaded.value);
            let undo = state.snapshot_for_history();
            let scene = crate::editor_state_to_layout_scene(&state);
            // What a save writes opens again.
            let saved = serde_json::to_string(&state.doc).expect("serializes");
            let again = load_canonical(&saved).expect("opens again");
            assert_eq!(again.value.children, state.doc.children);
            drop((undo, scene, state, again));
        }
    });
}

/// The loader moves to a stack that fits the source, so a small caller
/// (Windows' 1 MiB main thread) opens the deepest document too.
#[test]
fn the_deepest_document_loads_from_a_small_stack() {
    let depth = on_stack(256 * 1024, || {
        load_canonical(&frames(MAX_NODE_DEPTH, false, "")).map(|l| document_depth(&l.value))
    });
    assert_eq!(depth.expect("loads"), MAX_NODE_DEPTH);
}

#[test]
fn a_deeper_document_is_refused_with_a_typed_error() {
    on_stack(256 * 1024, || {
        for depth in [MAX_NODE_DEPTH + 1, 200, 5_000, 200_000] {
            assert_too_deep(&frames(depth, false, ""));
        }
        assert_too_deep(&frames(MAX_NODE_DEPTH + 1, true, ""));
        assert_too_deep(&frames(MAX_NODE_DEPTH + 1, false, PRESERVE));
        // Brackets that never close, and nesting outside the node tree.
        assert_too_deep(&"[".repeat(1_000_000));
        assert_too_deep(&format!(
            r#"{{"version":"1.0.0","children":[],"future":{}{}}}"#,
            "[".repeat(5_000),
            "]".repeat(5_000)
        ));
    });
}

/// A write is checked by node depth only, so the brackets below the deepest
/// node must leave the file openable.
#[test]
fn deep_fields_on_the_deepest_node_still_load() {
    let nested = format!(
        "{}{}",
        r#"{"a":"#.repeat(100),
        "1".to_string() + &"}".repeat(100)
    );
    let src = frames(MAX_NODE_DEPTH, true, "").replacen(
        &format!(r#""id":"nest-{}","#, MAX_NODE_DEPTH - 1),
        &format!(
            r#""id":"nest-{}","futureField":{nested},"#,
            MAX_NODE_DEPTH - 1
        ),
        1,
    );
    assert!(src.contains("futureField"));
    let loaded = on_stack(MODE_STACK_BYTES, move || {
        load_canonical(&src).map(|l| document_depth(&l.value))
    });
    assert_eq!(loaded.expect("loads"), MAX_NODE_DEPTH);
}
