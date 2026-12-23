//! `affected_roots`: what an edit reaches, and when it cannot tell.

use super::*;
use jian_ops_schema::PenDocument;

fn state() -> EditorState {
    let doc: PenDocument = serde_json::from_value(serde_json::json!({
        "version": "1.0", "children": [],
        "pages": [
            {"id": "p1", "name": "One", "children": [
                {"type": "frame", "id": "a", "children": [{"type": "rectangle", "id": "a1"}]},
                {"type": "frame", "id": "b", "children": [
                    {"type": "ref", "id": "b1", "ref": "outer"}]},
                {"type": "frame", "id": "c", "children": [{"type": "rectangle", "id": "c1"}]}
            ]},
            {"id": "p2", "name": "Two", "children": [
                {"type": "frame", "id": "inner", "reusable": true, "children": [
                    {"type": "rectangle", "id": "inner1"}]},
                {"type": "frame", "id": "outer", "reusable": true, "children": [
                    {"type": "ref", "id": "outer1", "ref": "inner"}]}
            ]}
        ]
    }))
    .expect("document");
    EditorState::from_document(doc)
}

fn roots_of(before: &EditorState, after: &EditorState) -> Option<Vec<(usize, Vec<String>)>> {
    affected_roots(before, after).map(|pages| {
        pages
            .into_iter()
            .map(|page| {
                let mut ids: Vec<String> = page.roots.into_iter().collect();
                ids.sort();
                (page.page_index, ids)
            })
            .collect()
    })
}

fn page(state: &mut EditorState, index: usize) -> &mut Vec<PenNode> {
    &mut state.doc.pages.as_mut().expect("pages")[index].children
}

fn rename(node: &mut PenNode) {
    node.base_mut().name = Some("Edited".into());
}

#[test]
fn an_edit_reaches_its_own_root_only() {
    let before = state();
    assert_eq!(roots_of(&before, &before.clone()), Some(vec![]));
    let mut after = before.clone();
    rename(&mut page(&mut after, 0)[0].children_mut().expect("board")[0]);
    assert_eq!(roots_of(&before, &after), Some(vec![(0, vec!["a".into()])]));
}

#[test]
fn an_edited_component_reaches_every_instance_through_other_components() {
    let before = state();
    let mut after = before.clone();
    rename(&mut page(&mut after, 1)[0].children_mut().expect("master")[0]);
    assert_eq!(
        roots_of(&before, &after),
        Some(vec![
            (0, vec!["b".into()]),
            (1, vec!["inner".into(), "outer".into()])
        ])
    );
    // Deleting a master reaches them too.
    let mut after = before.clone();
    page(&mut after, 1).remove(0);
    assert_eq!(
        roots_of(&before, &after),
        Some(vec![(0, vec!["b".into()]), (1, vec!["outer".into()])])
    );
}

#[test]
fn a_root_repeating_a_changed_id_is_reached() {
    let before = state();
    let mut after = before.clone();
    page(&mut after, 0)[0].children_mut().expect("board")[0]
        .base_mut()
        .id = "c1".into();
    assert_eq!(
        roots_of(&before, &after),
        Some(vec![(0, vec!["a".into(), "c".into()])])
    );
}

#[test]
fn variable_bindings_reach_the_root_that_holds_the_node() {
    let before = state();
    let mut after = before.clone();
    after
        .ui
        .variables
        .fill_refs
        .insert(crate::NodeId::new("c1"), "primary".into());
    assert_eq!(roots_of(&before, &after), Some(vec![(0, vec!["c".into()])]));
}

#[test]
fn a_change_every_root_may_read_is_not_narrowed() {
    let before = state();
    let edits: [fn(&mut EditorState); 3] = [
        |state| state.doc.variables = Some(Default::default()),
        |state| state.doc.themes = Some(Default::default()),
        |state| state.editor_ui.preserve_authored_geometry ^= true,
    ];
    for edit in edits {
        let mut after = before.clone();
        edit(&mut after);
        assert_eq!(roots_of(&before, &after), None);
    }
    // Pages that share an id cannot be told apart.
    let mut twins = before.clone();
    twins.doc.pages.as_mut().expect("pages")[1].id = "p1".into();
    assert_eq!(roots_of(&twins, &before), None);
}

#[test]
fn many_roots_compare_the_same_on_several_threads() {
    let mut before = state();
    let template = page(&mut before, 0)[0].clone();
    for i in 0..PARALLEL_ROOTS * 2 {
        let mut root = template.clone();
        root.base_mut().id = format!("r{i}");
        root.children_mut().expect("board")[0].base_mut().id = format!("r{i}-leaf");
        page(&mut before, 0).push(root);
    }
    let mut after = before.clone();
    let last = page(&mut after, 0).len() - 1;
    rename(&mut page(&mut after, 0)[last]);
    let id = format!("r{}", PARALLEL_ROOTS * 2 - 1);
    assert_eq!(roots_of(&before, &after), Some(vec![(0, vec![id])]));
}
