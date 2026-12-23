//! Tests for `mcp::extra_read_tools::GetNodeChildren`.
//!
//! Ported off the old shell-core `Document` onto `de_editor_core::
//! EditorState`.

use super::extra_read_tools::*;
use super::test_fixtures::{frame, rect, state_with, text};
use super::{McpTool, ToolErrorCode, ToolOutcome};
use de_editor_core::EditorState;
use std::collections::BTreeMap;

fn state_with_frame_and_two_children() -> EditorState {
    let child_a = rect("n20", "a", 10.0, 10.0, 30.0, 30.0);
    let child_b = text("n21", "b", 50.0, 10.0, 30.0, 20.0, "b");
    let f = frame(
        "n10",
        "frame",
        0.0,
        0.0,
        200.0,
        100.0,
        vec![child_a, child_b],
    );
    state_with(vec![f])
}

#[test]
fn get_node_children_returns_count_and_ids_for_known_parent() {
    let s = state_with_frame_and_two_children();
    let tool = get_node_children_snapshot(&s);
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), "n10".into());
    match tool.call(&args) {
        ToolOutcome::Ok(out) => {
            assert_eq!(out.get("count"), Some(&"2".to_string()));
            assert_eq!(out.get("ids"), Some(&"n20,n21".to_string()));
            assert_eq!(out.get("child_0_id"), Some(&"n20".to_string()));
            assert_eq!(out.get("child_0_kind"), Some(&"rectangle".to_string()));
            assert_eq!(out.get("child_1_kind"), Some(&"text".to_string()));
        }
        other => panic!("expected Ok, got {other:?}"),
    }
}

#[test]
fn get_node_children_errors_on_unknown_id() {
    let s = state_with_frame_and_two_children();
    let tool = get_node_children_snapshot(&s);
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), "n9999".into());
    match tool.call(&args) {
        ToolOutcome::Err(code, msg) => {
            assert_eq!(code, ToolErrorCode::ToolFailed);
            assert!(msg.contains("9999"));
        }
        other => panic!("expected ToolFailed, got {other:?}"),
    }
}

#[test]
fn get_node_children_returns_empty_for_leaf_id() {
    let s = state_with_frame_and_two_children();
    let tool = get_node_children_snapshot(&s);
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), "n20".into());
    match tool.call(&args) {
        ToolOutcome::Ok(out) => {
            assert_eq!(out.get("count"), Some(&"0".to_string()));
            assert_eq!(out.get("ids"), Some(&"".to_string()));
        }
        other => panic!("expected Ok(count=0) for known leaf, got {other:?}"),
    }
}

#[test]
fn get_node_children_returns_empty_for_known_container_without_children() {
    // An empty Frame at the page root — known id, no children.
    let f = frame("n42", "empty", 0.0, 0.0, 100.0, 100.0, vec![]);
    let s = state_with(vec![f]);
    let tool = get_node_children_snapshot(&s);
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), "n42".into());
    match tool.call(&args) {
        ToolOutcome::Ok(out) => assert_eq!(out.get("count"), Some(&"0".to_string())),
        other => panic!("expected Ok(count=0) for empty container, got {other:?}"),
    }
}

#[test]
fn get_node_children_rejects_missing_arg() {
    let s = state_with_frame_and_two_children();
    let tool = get_node_children_snapshot(&s);
    match tool.call(&BTreeMap::new()) {
        ToolOutcome::Err(code, _) => assert_eq!(code, ToolErrorCode::MissingArgument),
        other => panic!("expected MissingArgument, got {other:?}"),
    }
}

#[test]
fn get_node_children_rejects_unknown_string_id() {
    let s = state_with_frame_and_two_children();
    let tool = get_node_children_snapshot(&s);
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), "not-a-known-id".into());
    match tool.call(&args) {
        ToolOutcome::Err(code, _) => assert_eq!(code, ToolErrorCode::ToolFailed),
        other => panic!("expected ToolFailed, got {other:?}"),
    }
}

/// The lookup answers what the record of every node used to: the last node
/// of a repeated id, on any page, with its own parent, bounds and bindings.
#[test]
fn get_node_answers_like_a_record_of_every_node() {
    use de_editor_core::{EditorState, NodeId, PenNodeExt};
    use jian_ops_schema::node::PenNode;

    fn walk(nodes: &[PenNode], parent: &str, out: &mut BTreeMap<String, (String, String, f64)>) {
        for node in nodes {
            let bounds = de_editor_core::geometry::aggregate_bounds(node);
            let name = node.base().name.clone().unwrap_or_default();
            out.insert(node.id_str().into(), (parent.into(), name, bounds.x));
            if let Some(children) = node.children() {
                walk(children, node.id_str(), out);
            }
        }
    }
    let leaf = |id: &str, name: &str, x: i32| serde_json::json!({"type": "rectangle", "id": id, "name": name, "x": x, "y": 0, "width": 5, "height": 5});
    let doc = serde_json::json!({"version": "1.0", "children": [], "pages": [
        {"id": "p1", "name": "One", "children": [
            {"type": "group", "id": "g", "name": "Group", "children": [leaf("twin", "First", 1), leaf("only", "Only", 7)]},
            leaf("top", "Top", 3)]},
        {"id": "p2", "name": "Two", "children": [
            {"type": "group", "id": "twin", "name": "Second", "children": [leaf("twin", "Last", 9)]}]}]});
    let mut state = EditorState::from_document(serde_json::from_value(doc).expect("document"));
    state
        .ui
        .variables
        .fill_refs
        .insert(NodeId::new("only"), "brand".into());
    let mut expected = BTreeMap::new();
    for page in state.doc.pages.iter().flatten() {
        walk(&page.children, "", &mut expected);
    }
    assert_eq!(expected.len(), 4);
    let tool = crate::get_node_snapshot(&state);
    for (id, (parent, name, x)) in &expected {
        let args = BTreeMap::from([("node_id".to_string(), id.clone())]);
        let ToolOutcome::Ok(got) = tool.call(&args) else {
            panic!("{id} is found");
        };
        assert_eq!((&got["parent_id"], &got["name"]), (parent, name), "{id}");
        assert_eq!(got["x"], (x.round() as i32).to_string(), "{id}");
        assert_eq!(got["fill_ref"], if id == "only" { "brand" } else { "" });
    }
}
