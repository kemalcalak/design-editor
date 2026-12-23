//! `snapshot_layout` lays out and records only what a call shows; its reply
//! must be the one cut out of the whole page's records.

use super::*;

/// The reply as it was made before: every node of the page recorded, the
/// call's nodes selected, each one's children searched among all of them.
fn from_the_whole_page(
    state: &EditorState,
    index: usize,
    parent: Option<&str>,
    max_depth: u32,
) -> Option<Value> {
    fn nest(selected: &[&LayoutRecord], parent: &str, offset: (f64, f64)) -> Vec<Value> {
        selected
            .iter()
            .filter(|record| record.ancestors.last().map_or("", String::as_str) == parent)
            .map(|record| {
                let mut entry = layout_entry_value(record, &ByParent::new(), offset);
                let children = nest(selected, &record.id, offset);
                if !children.is_empty() {
                    entry["children"] = Value::Array(children);
                }
                entry
            })
            .collect()
    }
    let scene = de_pen_loader::editor_state_to_page_layout_scene(state, index);
    let mut meta = BTreeMap::new();
    collect_node_meta(page_roots(state, index), &mut meta);
    let records = scene_layout_records(&scene.pages[index].children, &meta, None, u32::MAX);
    let found = match parent {
        Some(id) => Some(records.iter().find(|record| record.id == id)?),
        None => None,
    };
    let selected: Vec<&LayoutRecord> = records
        .iter()
        .filter(|record| match (parent, found) {
            (Some(id), Some(found)) => {
                record.ancestors.iter().any(|above| above == id)
                    && record.depth <= found.depth + max_depth + 1
            }
            _ => record.depth <= max_depth,
        })
        .collect();
    let offset = found.map_or((0.0, 0.0), |found| (found.x, found.y));
    Some(json!({ "layout": nest(&selected, parent.unwrap_or(""), offset) }))
}

fn board(id: &str, x: i32, extra: Vec<Value>) -> Value {
    let mut children = vec![
        json!({"type": "text", "id": format!("{id}-a"), "content": "Some words that wrap",
               "fontSize": 30, "x": 10, "y": 5, "width": 120}),
        json!({"type": "text", "id": format!("{id}-b"), "content": "Under", "fontSize": 30, "x": 10, "y": 30}),
        json!({"type": "frame", "id": format!("{id}-col"), "name": "Column", "x": 200, "y": 0, "layout": "vertical",
               "gap": 7, "padding": 5, "clipContent": true, "width": 90, "height": 60, "children": [
            {"type": "text", "id": format!("{id}-t"), "content": "In a column", "fontSize": 14},
            {"type": "frame", "id": format!("{id}-in"), "layout": "horizontal", "children": [
                {"type": "rectangle", "id": format!("{id}-r"), "width": 200, "height": 20}]}]}),
    ];
    children.extend(extra);
    json!({"type": "frame", "id": id, "x": x, "y": 40, "width": 400, "height": 300, "children": children})
}

fn grid(id: &str) -> Value {
    json!({"type": "frame", "id": id, "layout": "grid", "columns": 2,
           "width": 200, "height": 100, "children": [
        {"type": "rectangle", "id": format!("{id}-1"), "width": 20, "height": 20},
        {"type": "rectangle", "id": format!("{id}-2"), "width": 20, "height": 20}]})
}

fn editor(roots: Vec<Value>) -> EditorState {
    let doc = json!({"version": "1.0", "children": [], "pages": [
        {"id": "p1", "name": "One", "children": roots},
        {"id": "p2", "name": "Two", "children": [board("z", 0, vec![])]}]});
    EditorState::from_document(serde_json::from_value(doc).expect("document"))
}

fn page_of_boards() -> Vec<Value> {
    let mut master = board("master", 1500, vec![]);
    master["reusable"] = json!(true);
    let instance = |id: &str| json!({"type": "ref", "id": id, "ref": "master", "x": 3, "y": 4});
    vec![
        board("a", 0, vec![grid("a-grid")]),
        board("b", 500, vec![instance("b-inst")]),
        master,
        instance("top-inst"),
        json!({"type": "rectangle", "id": "loose", "x": 1.5, "y": 2.25, "width": 10, "height": 10}),
    ]
}

/// Compare every node of page one, at several depths. Returns how many
/// reads laid out one root.
fn check(state: &EditorState, case: &str) -> usize {
    let scene = de_pen_loader::editor_state_to_page_layout_scene(state, 0);
    let mut ids = Vec::new();
    fn collect(nodes: &[SceneNode], out: &mut Vec<String>) {
        for node in nodes {
            out.push(node.id.clone());
            collect(&node.children, out);
        }
    }
    collect(&scene.pages[0].children, &mut ids);
    ids.push("missing".into());
    let parents = std::iter::once(None).chain(ids.iter().map(|id| Some(id.as_str())));
    let tool = snapshot_layout_snapshot(state);
    let mut narrow = 0;
    for parent in parents {
        narrow += usize::from(
            parent.is_some_and(|id| root_deciding_layout_of(page_roots(state, 0), id).is_some()),
        );
        for depth in [0, 1, 2, 9] {
            let mut args = BTreeMap::from([("maxDepth".to_string(), depth.to_string())]);
            if let Some(id) = parent {
                args.insert("parentId".into(), id.into());
            }
            let got = match tool.call(&args) {
                ToolOutcome::OkJson(json) => Some(json),
                ToolOutcome::Err(..) => None,
                other => panic!("{other:?}"),
            };
            let expected = from_the_whole_page(state, 0, parent, depth).map(|v| v.to_string());
            assert_eq!(got, expected, "{case}: {parent:?} to depth {depth}");
        }
    }
    narrow
}

#[test]
fn a_reply_is_cut_out_of_the_whole_page() {
    let state = editor(page_of_boards());
    let whole = from_the_whole_page(&state, 0, Some("a"), 1).expect("a board");
    assert!(
        whole.to_string().contains("\"cell\""),
        "grid cells are covered"
    );
    let narrow = check(&state, "boards");
    assert!(narrow > 25, "most reads lay out one board ({narrow})");
}

#[test]
fn a_repeated_id_reads_the_whole_page() {
    let mut twins = page_of_boards();
    twins[1]["children"][1]["id"] = json!("a-b");
    let state = editor(twins);
    check(&state, "one id on two boards");
    let roots = page_roots(&state, 0);
    assert!(root_deciding_layout_of(roots, "a-col").is_none());
    assert!(root_deciding_layout_of(roots, "b-col").is_none());
    assert!(root_deciding_layout_of(roots, "master-col").is_some());

    // An authored id that reads like another board's instance content.
    let mut posing = page_of_boards();
    posing[0]["children"][0]["id"] = json!("b-inst__master-a");
    let state = editor(posing);
    check(&state, "an instance path as an id");
    let roots = page_roots(&state, 0);
    assert!(root_deciding_layout_of(roots, "a").is_none());
    assert!(root_deciding_layout_of(roots, "b").is_none());

    // Twice on one board: that board still decides alone.
    let mut twice = page_of_boards();
    twice[0]["children"][1]["id"] = json!("a-t");
    let state = editor(twice);
    check(&state, "one id twice on a board");
    assert!(root_deciding_layout_of(page_roots(&state, 0), "a-t").is_some());
}
