//! `batch_design` programs whose lines name different places (#534): each
//! top-level node lands in the parent its own line names.

use std::collections::BTreeMap;

use de_editor_core::{EditorState, PenNodeExt};
use jian_ops_schema::node::PenNode;

use super::batch_design::dispatch_phase;
use super::batch_program_test_support::{binding_id, call_operations};
use super::test_fixtures::{frame, state_with, text};
use super::{EditorCommand, McpTool, ToolOutcome};
use crate::batch_design_snapshot;

const BOX: &str = r#"{"type":"frame","name":"Box","width":100,"height":40}"#;

/// A page with one frame `card` holding a text, so it is no empty starter.
fn page_with_card() -> EditorState {
    let title = text("title", "Title", 0.0, 0.0, 80.0, 20.0, "Hello");
    state_with(vec![frame(
        "card",
        "Card",
        0.0,
        0.0,
        300.0,
        200.0,
        vec![title],
    )])
}

fn ids(nodes: &[PenNode]) -> Vec<String> {
    nodes.iter().map(|n| n.id_str().to_string()).collect()
}

fn child_ids(state: &EditorState, id: &str) -> Vec<String> {
    let node = state
        .active_children()
        .iter()
        .find(|n| n.id_str() == id)
        .unwrap_or_else(|| panic!("{id} is no page root"));
    node.children().map_or_else(Vec::new, |c| ids(c))
}

#[test]
fn each_line_lands_in_the_parent_it_names_in_either_order() {
    for root_first in [false, true] {
        let mut state = page_with_card();
        let inside = format!("a=I(\"card\", {BOX})");
        let at_root = format!("b=I(null, {BOX})");
        let program = if root_first {
            format!("{at_root}\n{inside}")
        } else {
            format!("{inside}\n{at_root}")
        };

        let (result, command) = call_operations(&state, &program);
        let (a, b) = (binding_id(&result, "a"), binding_id(&result, "b"));
        assert!(result.get("warnings").is_none(), "{result}");
        assert_eq!(result["nodeCount"], 4, "{result}");

        assert!(state.apply(command.expect("command")));
        assert_eq!(ids(state.active_children()), ["card".to_string(), b]);
        assert_eq!(child_ids(&state, "card"), ["title".to_string(), a]);

        assert!(state.undo(), "one step undoes the whole program");
        assert_eq!(ids(state.active_children()), ["card"]);
        assert_eq!(child_ids(&state, "card"), ["title"]);
        assert!(!state.undo(), "nothing else was recorded");
    }
}

#[test]
fn children_follow_their_binding_even_when_it_is_defined_later() {
    let mut state = page_with_card();
    let program = format!(
        "x=I(b, {BOX})\na=I(\"card\", {BOX})\nb=I(null, {BOX})\ny=I(a, {BOX})\nc=I(null, {BOX})"
    );
    let (result, command) = call_operations(&state, &program);
    assert!(state.apply(command.expect("command")));

    let id = |binding: &str| binding_id(&result, binding);
    assert_eq!(
        ids(state.active_children()),
        ["card".to_string(), id("b"), id("c")]
    );
    assert_eq!(child_ids(&state, &id("b")), [id("x")]);
    let PenNode::Frame(card) = &state.active_children()[0] else {
        panic!("card is a frame");
    };
    let inside = &card.children.as_ref().expect("children")[1];
    assert_eq!(inside.id_str(), id("a"));
    assert_eq!(ids(inside.children().expect("children")), [id("y")]);
}

/// A page-root insert takes the place of an empty root frame; an empty
/// parent the same program fills must not be the one that goes.
#[test]
fn an_empty_parent_is_filled_not_replaced() {
    // Only an unnamed or "Frame" root counts as a starter to replace.
    let mut state = state_with(vec![frame("card", "Frame", 0.0, 0.0, 300.0, 200.0, vec![])]);
    let program = format!("b=I(null, {BOX})\na=I(\"card\", {BOX})");
    let (result, command) = call_operations(&state, &program);
    assert!(state.apply(command.expect("command")));
    assert_eq!(
        ids(state.active_children()),
        ["card".to_string(), binding_id(&result, "b")]
    );
    assert_eq!(child_ids(&state, "card"), [binding_id(&result, "a")]);
}

#[test]
fn an_unknown_parent_still_falls_back_to_the_page_root_with_a_warning() {
    let mut state = page_with_card();
    let program = format!("a=I(\"sec\", {BOX})\nb=I(null, {BOX})");
    let (result, command) = call_operations(&state, &program);
    let warnings = result["warnings"].as_array().expect("warnings");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].as_str().unwrap().contains("'sec'"));
    assert!(state.apply(command.expect("command")));
    assert_eq!(
        ids(state.active_children()),
        [
            "card".to_string(),
            binding_id(&result, "a"),
            binding_id(&result, "b")
        ]
    );
}

#[test]
fn hoisted_state_stays_in_the_one_batch() {
    let mut state = page_with_card();
    let program = format!(
        "a=I(\"card\", {})\nb=I(null, {BOX})",
        r#"{"type":"frame","name":"S","width":10,"height":10,"state":{"open":{"type":"bool","default":false}}}"#
    );
    let mut args = BTreeMap::new();
    args.insert("operations".to_string(), program);
    let outcome = batch_design_snapshot(&state).call(&args);
    let ToolOutcome::OkJsonWithCommand(_, command) = outcome else {
        panic!("expected a command, got {outcome:?}");
    };
    let EditorCommand::Batch { commands } = &command else {
        panic!("expected a batch, got {command:?}");
    };
    assert!(matches!(commands[0], EditorCommand::MergeAppState { .. }));
    assert_eq!(commands.len(), 3);
    assert!(state.apply(command));
    assert_eq!(state.active_children().len(), 2);
}

/// The phase tools take the same programs without a document snapshot.
#[test]
fn phase_tools_split_the_program_too() {
    let mut state = page_with_card();
    let mut args = BTreeMap::new();
    args.insert(
        "operations".to_string(),
        format!("b=I(null, {BOX})\na=I(\"card\", {BOX})"),
    );
    let outcome = dispatch_phase(&args, "content");
    let ToolOutcome::OkWithCommand(_, command) = outcome else {
        panic!("expected a command, got {outcome:?}");
    };
    assert!(state.apply(command));
    assert_eq!(state.active_children().len(), 2);
    assert_eq!(child_ids(&state, "card").len(), 2);
}
