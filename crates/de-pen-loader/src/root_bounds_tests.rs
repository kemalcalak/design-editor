//! Kept bounds are the ones of the whole-page scene.

use super::*;
use de_editor_core::PenNodeExt;
use jian_ops_schema::variable::VariableDefinition;

/// Boards on two pages: flex rows, wrapped text, a child hanging out of its
/// board, an instance of a master on the second page.
fn state(boards: usize) -> EditorState {
    let board = |page: usize, b: usize| {
        serde_json::json!({
            "type": "frame", "id": format!("p{page}b{b}"), "x": b * 240, "y": 10 * b,
            "width": 200, "layout": "vertical", "gap": "$gap", "clipContent": false,
            "children": [
                {"type": "text", "id": format!("p{page}b{b}-text"), "width": "fill_container",
                 "textGrowth": "fixed-width", "fontSize": 12,
                 "content": "a paragraph that wraps over a few lines ".repeat(1 + b % 3)},
                {"type": "rectangle", "id": format!("p{page}b{b}-wide"), "width": 180 + 30 * b, "height": 20},
                {"type": "ref", "id": format!("p{page}b{b}-card"), "ref": "card"}
            ]
        })
    };
    let mut second: Vec<_> = (0..2).map(|b| board(1, b)).collect();
    second.push(serde_json::json!({
        "type": "frame", "id": "card", "reusable": true, "x": 900, "width": 80, "height": 30,
        "children": [{"type": "text", "id": "card-text", "content": "Card", "fontSize": 10}]
    }));
    let first: Vec<_> = (0..boards).map(|b| board(0, b)).collect();
    let doc = serde_json::from_value(serde_json::json!({
        "version": "1.0.0",
        "variables": {"gap": {"type": "number", "value": 6}},
        "pages": [{"id": "p0", "name": "One", "children": first},
                  {"id": "p1", "name": "Two", "children": second}],
        "children": []
    }))
    .expect("fixture");
    let mut state = EditorState::from_document(doc);
    state.commit_history();
    state.mark_document_changed();
    state
}

fn roots(state: &mut EditorState, page: usize) -> &mut Vec<PenNode> {
    &mut state.doc.pages.as_mut().expect("pages")[page].children
}

/// Measure, compare with the scene, return how many roots were kept.
fn check(bounds: &mut RootBounds, state: &EditorState, page: usize) -> usize {
    let got = bounds.measure(state, page);
    let scene = crate::editor_state_to_page_layout_scene(state, page);
    let page = scene.active_page().expect("page");
    let want = bounds_of(&page.children);
    assert_eq!(got, want);
    bounds.kept
}

#[test]
fn only_the_roots_that_changed_are_measured_again() {
    let (mut bounds, mut state) = (RootBounds::default(), state(12));
    assert_eq!(check(&mut bounds, &state, 0), 0);
    assert_eq!(check(&mut bounds, &state, 0), 12);

    // Written straight into the document: no revision, no undo step.
    roots(&mut state, 0)[3].base_mut().x = Some(-500.0);
    assert_eq!(check(&mut bounds, &state, 0), 11);

    let moved = roots(&mut state, 0).remove(5);
    roots(&mut state, 0).insert(0, moved);
    let mut fresh = roots(&mut state, 0)[1].clone();
    fresh.base_mut().id = "fresh".into();
    for child in fresh.children_mut().into_iter().flatten() {
        child.base_mut().id.push_str("-fresh");
    }
    roots(&mut state, 0).push(fresh);
    assert_eq!(check(&mut bounds, &state, 0), 12);
    roots(&mut state, 0).truncate(4);
    assert_eq!(check(&mut bounds, &state, 0), 4);
}

#[test]
fn what_the_roots_were_measured_with_counts_too() {
    let (mut bounds, mut state) = (RootBounds::default(), state(9));
    check(&mut bounds, &state, 0);

    // The master of every board's instance, on the other page.
    let PenNode::Frame(card) = &mut roots(&mut state, 1)[2] else {
        panic!("a frame");
    };
    card.container.width = Some(jian_ops_schema::sizing::SizingBehavior::Number(400.0));
    assert_eq!(check(&mut bounds, &state, 0), 0);
    assert_eq!(check(&mut bounds, &state, 0), 9);

    let gap: VariableDefinition =
        serde_json::from_value(serde_json::json!({"type": "number", "value": 40})).expect("gap");
    state
        .doc
        .variables
        .as_mut()
        .expect("variables")
        .insert("gap".into(), gap);
    assert_eq!(check(&mut bounds, &state, 0), 0);

    // Another page, another file, another layout mode.
    assert_eq!(check(&mut bounds, &state, 1), 0);
    assert_eq!(check(&mut bounds, &self::state(9), 1), 0);
    state.editor_ui.preserve_authored_geometry = true;
    check(&mut bounds, &state, 0);
    check(&mut bounds, &state, 0);
}

#[test]
fn an_id_on_two_roots_measures_the_page_whole() {
    let (mut bounds, mut state) = (RootBounds::default(), state(10));
    check(&mut bounds, &state, 0);
    let twin = roots(&mut state, 0)[2].clone();
    roots(&mut state, 0).push(twin);
    check(&mut bounds, &state, 0);
    roots(&mut state, 0).pop();
    assert_eq!(check(&mut bounds, &state, 0), 0);
    roots(&mut state, 0).clear();
    check(&mut bounds, &state, 0);
}
