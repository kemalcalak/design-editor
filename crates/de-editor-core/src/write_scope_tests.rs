use super::*;

fn node(value: serde_json::Value) -> PenNode {
    serde_json::from_value(value).expect("node")
}

#[test]
fn a_frame_lifted_to_the_top_level_is_not_a_new_root() {
    let mut state = EditorState::new();
    *state.active_children_mut() = vec![node(serde_json::json!(
        {"type":"group","id":"g","children":[
            {"type":"frame","id":"phone","width":375,"height":"fit_content"}
        ]}
    ))];
    let baseline = WriteBaseline::capture(&state);

    let phone = state.active_children_mut()[0]
        .children_mut()
        .expect("group children")
        .remove(0);
    state.active_children_mut().push(phone);

    let scope = baseline.scope_after(&state);
    assert!(scope.new_roots.is_empty(), "{scope:?}");
    assert!(scope.extended_roots.is_empty(), "{scope:?}");
    assert!(baseline.new_roots_after(&state).is_empty());
}

#[test]
fn switching_the_active_page_scopes_nothing() {
    let mut state = EditorState::new();
    state.doc.pages = Some(
        serde_json::from_value(serde_json::json!([
            {"id":"p1","name":"One","children":[]},
            {"id":"p2","name":"Two","children":[
                {"type":"frame","id":"phone","width":375,"height":"fit_content"}
            ]}
        ]))
        .expect("pages"),
    );
    state.ui.active_page_index = 0;
    let baseline = WriteBaseline::capture(&state);

    state.ui.active_page_index = 1;

    let scope = baseline.scope_after(&state);
    assert!(
        scope.new_roots.is_empty() && scope.touched.is_empty(),
        "{scope:?}"
    );
    assert!(baseline.new_roots_after(&state).is_empty());
}

#[test]
fn a_repeated_id_does_not_count_as_changed() {
    let mut state = EditorState::new();
    *state.active_children_mut() = vec![
        node(serde_json::json!({"type":"rectangle","id":"dup","name":"A","width":10,"height":10})),
        node(serde_json::json!({"type":"rectangle","id":"dup","name":"B","width":20,"height":20})),
    ];
    let baseline = WriteBaseline::capture(&state);

    let scope = baseline.scope_after(&state);
    assert!(scope.touched.is_empty(), "{scope:?}");
}

#[test]
fn new_roots_after_matches_the_scope_new_roots() {
    let mut state = EditorState::new();
    *state.active_children_mut() = vec![node(serde_json::json!(
        {"type":"frame","id":"board","width":375,"height":812,"children":[]}
    ))];
    let baseline = WriteBaseline::capture(&state);

    state.active_children_mut()[0]
        .children_mut()
        .expect("board children")
        .push(node(serde_json::json!(
            {"type":"rectangle","id":"added","width":10,"height":10}
        )));
    state.active_children_mut().push(node(serde_json::json!(
        {"type":"frame","id":"screen","width":375,"height":812}
    )));

    let scope = baseline.scope_after(&state);
    assert_eq!(scope.new_roots, vec!["screen".to_string()]);
    assert_eq!(scope.extended_roots, vec!["board".to_string()]);
    assert!(scope.is_new_root("screen") && !scope.is_new_root("board"));
    assert!(scope.is_new_or_extended_root("board"));
    assert_eq!(
        baseline.new_roots_after(&state),
        BTreeSet::from(["screen".to_string()])
    );
}

/// Every way a write can reshape a page: both baselines must name the same
/// scope, whether the shared one had an anchor or not.
#[test]
fn a_shared_baseline_scopes_like_a_fingerprinted_one() {
    let board = |id: &str| {
        node(
            serde_json::json!({"type":"frame","id":id,"name":"Board","width":375,"height":812,
            "layout":"vertical","children":[
                {"type":"group","id":format!("{id}-group"),"children":[
                    {"type":"rectangle","id":format!("{id}-box"),"width":10,"height":10}]},
                {"type":"text","id":format!("{id}-label"),"content":"Label"}]}),
        )
    };
    let leaf =
        |id: &str| node(serde_json::json!({"type":"rectangle","id":id,"width":5,"height":5}));
    type Edit<'a> = (&'a str, Box<dyn Fn(&mut Vec<PenNode>) + 'a>);
    let edits: Vec<Edit> = vec![
        ("nothing", Box::new(|_| {})),
        ("reorder", Box::new(|roots| roots.reverse())),
        ("delete", Box::new(|roots| drop(roots.remove(1)))),
        ("new root", Box::new(|roots| roots.insert(0, board("new")))),
        (
            "rename",
            Box::new(|roots| roots[1].base_mut().name = Some("Other".into())),
        ),
        (
            "extend",
            Box::new(|roots| roots[2].children_mut().expect("board").push(leaf("added"))),
        ),
        (
            "move between roots",
            Box::new(|roots| {
                let moved = roots[0].children_mut().expect("board").remove(0);
                roots[2].children_mut().expect("board").push(moved);
            }),
        ),
        (
            "lift to the root",
            Box::new(|roots| {
                let lifted = roots[0].children_mut().expect("board").remove(1);
                roots.push(lifted);
            }),
        ),
        (
            "repeat an id with other fields",
            Box::new(|roots| {
                let mut twin = leaf("b0-box");
                twin.base_mut().name = Some("Twin".into());
                roots.push(twin);
            }),
        ),
        (
            "repeat a whole root",
            Box::new(|roots| {
                let copy = roots[0].clone();
                roots.push(copy);
            }),
        ),
        (
            "swap ids",
            Box::new(|roots| {
                roots[0].base_mut().id = "b1".into();
                roots[1].base_mut().id = "b0".into();
            }),
        ),
    ];
    for (name, edit) in &edits {
        let mut state = EditorState::new();
        *state.active_children_mut() = vec![board("b0"), board("b1"), board("b2")];
        let anchor = SharedDoc::capture(&state.doc, None);
        let expected = WriteBaseline::capture(&state);
        let shared = [
            WriteBaseline::capture_shared(&state, None),
            WriteBaseline::capture_shared(&state, Some(&anchor)),
        ];
        edit(state.active_children_mut());
        let scope = expected.scope_after(&state);
        for baseline in &shared {
            let got = baseline.scope_after(&state);
            assert_eq!(got.new_roots, scope.new_roots, "{name}");
            assert_eq!(got.extended_roots, scope.extended_roots, "{name}");
            assert_eq!(got.touched, scope.touched, "{name}");
            assert_eq!(
                baseline.new_roots_after(&state),
                expected.new_roots_after(&state),
                "{name}"
            );
        }
    }
}
