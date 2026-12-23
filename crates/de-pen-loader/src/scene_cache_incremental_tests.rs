//! The board-by-board rebuild gives exactly the whole-page scene.

use super::*;
use de_editor_core::NodeId;

/// Three boards with flex rows and wrapped text; `$ink` and an instance of
/// a master on another page when `linked`.
fn state(linked: bool) -> EditorState {
    let ink = if linked { "$ink" } else { "#112233" };
    let board = |b: usize| {
        let instance = if linked {
            format!(r#",{{"type":"ref","id":"b{b}-card","ref":"card"}}"#)
        } else {
            String::new()
        };
        format!(
            r##"{{"type":"frame","id":"b{b}","name":"B{b}","x":{x},"y":0,"width":200,"layout":"vertical","gap":6,
            "children":[
              {{"type":"frame","id":"b{b}-row","width":"fill_container","layout":"horizontal","gap":4,"children":[
                 {{"type":"rectangle","id":"b{b}-icon","width":20,"height":20,"fill":[{{"type":"solid","color":"{ink}"}}]}},
                 {{"type":"text","id":"b{b}-label","content":"Label of board {b}","fontSize":14}}]}},
              {{"type":"text","id":"b{b}-body","width":"fill_container","textGrowth":"fixed-width","content":"a paragraph that wraps over a few lines","fontSize":12}}
              {instance}]}}"##,
            x = b * 240
        )
    };
    let boards: Vec<String> = (0..3).map(board).collect();
    let json = format!(
        r##"{{"version":"1.0.0","variables":{{"ink":{{"type":"color","value":"#224466"}}}},
        "pages":[
          {{"id":"p0","name":"One","children":[{}]}},
          {{"id":"p1","name":"Two","children":[
            {{"type":"frame","id":"card","name":"Card","reusable":true,"width":80,"height":30,
              "children":[{{"type":"text","id":"card-text","content":"Card","fontSize":10}}]}}]}}
        ],"children":[]}}"##,
        boards.join(",")
    );
    EditorState::from_document(jian_ops_schema::load_str(&json).expect("fixture").value)
}

fn page_nodes(state: &mut EditorState, page: usize) -> &mut Vec<PenNode> {
    &mut state.doc.pages.as_mut().expect("pages")[page].children
}

fn node<'a>(state: &'a mut EditorState, page: usize, id: &str) -> &'a mut PenNode {
    de_editor_core::walkers::find_node_mut(page_nodes(state, page), &NodeId::new(id))
        .expect("fixture node")
}

struct Session {
    state: EditorState,
    cache: SceneBuildCache,
    scene: LayoutScene,
}

impl Session {
    fn new(state: EditorState) -> Self {
        let mut session = Self {
            state,
            cache: SceneBuildCache::new(),
            scene: LayoutScene::default(),
        };
        session.check();
        // The first edit after opening rebuilds the page and remembers it.
        session.edit(|state| state.selection = Default::default());
        session
    }

    /// Refresh, then compare with the whole-page builder.
    fn check(&mut self) {
        self.cache.refresh(&self.state, &mut self.scene);
        let full = crate::editor_state_to_active_page_layout_scene(&self.state);
        assert_eq!(self.scene, full);
    }

    /// One undoable edit; returns the boards whose nodes were kept.
    fn edit(&mut self, edit: impl FnOnce(&mut EditorState)) -> Vec<String> {
        self.state.commit_history();
        edit(&mut self.state);
        self.checked()
    }

    fn checked(&mut self) -> Vec<String> {
        self.check();
        self.cache.kept_ids.clone()
    }
}

#[test]
fn an_edit_rebuilds_its_own_board_only() {
    for linked in [false, true] {
        let mut s = Session::new(state(linked));
        let kept = s.edit(|state| {
            node(state, 0, "b1-label").base_mut().name = Some("x".into());
            if let PenNode::Text(text) = node(state, 0, "b1-body") {
                text.content = jian_ops_schema::node::text::TextContent::Plain("short".into());
            }
        });
        assert_eq!(kept, ["b0", "b2"], "linked: {linked}");
        assert!(s.state.undo());
        assert_eq!(s.checked(), ["b0", "b2"]);
        assert!(s.state.redo());
        assert_eq!(s.checked(), ["b0", "b2"]);
    }
}

#[test]
fn reordered_removed_and_added_boards_keep_the_rest() {
    let mut s = Session::new(state(true));
    assert_eq!(
        s.edit(|state| page_nodes(state, 0).reverse()),
        ["b2", "b1", "b0"]
    );
    assert_eq!(
        s.edit(|state| {
            page_nodes(state, 0).remove(0);
        }),
        ["b1", "b0"]
    );
    let fresh = page_nodes(&mut state(false), 0).remove(2);
    assert_eq!(
        s.edit(|state| page_nodes(state, 0).insert(1, fresh)),
        ["b1", "b0"]
    );
}

#[test]
fn a_change_elsewhere_reaches_the_boards_that_use_it() {
    let mut s = Session::new(state(true));
    // The master sits on another page; every board shows an instance.
    let none: [&str; 0] = [];
    assert_eq!(
        s.edit(|state| {
            if let PenNode::Text(text) = node(state, 1, "card-text") {
                text.content = jian_ops_schema::node::text::TextContent::Plain("Renamed".into());
            }
        }),
        none
    );
    // A variable value recolours every bound node.
    assert_eq!(
        s.edit(|state| {
            state.apply(de_editor_core::EditorCommand::SetVariableColor {
                name: "ink".into(),
                hex: "#ff0000".into(),
            });
        }),
        none
    );
    // The editor's own fill binding of one node.
    s.state
        .ui
        .variables
        .fill_refs
        .insert(NodeId::new("b0-icon"), "ink".into());
    assert_eq!(s.checked(), none);
    s.state.editor_ui.preserve_authored_geometry = true;
    assert_eq!(s.checked(), none);
    s.state.ui.active_page_index = 1;
    assert_eq!(s.checked(), none);
}

#[test]
fn components_added_removed_or_nested_reach_their_instances() {
    let mut s = Session::new(state(true));
    let none: [&str; 0] = [];
    // An unrelated board next to the master changes nothing here.
    let all = ["b0", "b1", "b2"];
    let extra = page_nodes(&mut state(false), 0).remove(0);
    let edit = |state: &mut EditorState| page_nodes(state, 1).push(extra);
    // It repeats page 0's ids, but on another page.
    assert_eq!(s.edit(edit), all);
    // The master goes: its instances draw nothing. It comes back with undo.
    assert_eq!(
        s.edit(|state| {
            page_nodes(state, 1).remove(0);
        }),
        none
    );
    assert!(s.state.undo());
    assert_eq!(s.checked(), none);
    // The master gets an instance of a second one, then that one changes.
    let parse = |json: &str| -> PenNode { serde_json::from_str(json).expect("node") };
    s.edit(|state| {
        page_nodes(state, 1).push(parse(
            r#"{"type":"frame","id":"dot","reusable":true,"width":8,"height":8}"#,
        ));
        let card = node(state, 1, "card").children_mut().expect("children");
        card.push(parse(r#"{"type":"ref","id":"card-dot","ref":"dot"}"#));
    });
    assert_eq!(
        s.edit(|state| {
            let PenNode::Frame(dot) = node(state, 1, "dot") else {
                panic!("a frame");
            };
            dot.container.width = Some(jian_ops_schema::sizing::SizingBehavior::Number(31.0));
        }),
        none
    );
    // A top-level instance, first of a missing component, then of a real one.
    s.edit(|state| {
        let lost = r#"{"type":"ref","id":"top","ref":"later","x":0,"y":300}"#;
        page_nodes(state, 0).insert(1, parse(lost));
    });
    assert_eq!(
        s.edit(|state| node(state, 0, "b1").base_mut().x = Some(1.0)),
        ["b0", "top", "b2"]
    );
    s.edit(|state| {
        let later = r#"{"type":"frame","id":"later","reusable":true,"width":5,"height":5}"#;
        page_nodes(state, 1).push(parse(later));
    });
    let page = s.scene.active_page().expect("page");
    assert!(page.find("top").is_some());
}

#[test]
fn an_id_on_two_boards_falls_back_to_the_whole_page() {
    let mut s = Session::new(state(false));
    s.edit(|state| node(state, 0, "b2-icon").base_mut().id = "b0-icon".into());
    s.edit(|state| {
        if let PenNode::Rectangle(icon) = node(state, 0, "b0-icon") {
            icon.container.corner_radius =
                Some(jian_ops_schema::node::container::CornerRadius::Uniform(4.0));
        }
    });
    s.edit(|state| node(state, 0, "b2").base_mut().x = Some(900.0));
    // Repaired: boards are kept again from the next edit on.
    s.edit(|state| {
        de_editor_core::walkers::find_node_mut(
            std::slice::from_mut(&mut page_nodes(state, 0)[2]),
            &NodeId::new("b0-icon"),
        )
        .expect("the copy")
        .base_mut()
        .id = "b2-icon".into();
    });
    let kept = s.edit(|state| node(state, 0, "b1").base_mut().x = Some(5.0));
    assert_eq!(kept, ["b0", "b2"]);
}

#[test]
fn live_gestures_recheck_without_a_revision_and_drop_patched_boards() {
    let mut s = Session::new(state(false));
    s.state.commit_history();
    s.check();
    // A gesture frame: the tree moves on, the revision does not.
    node(&mut s.state, 0, "b0").base_mut().x = Some(33.0);
    s.cache.recheck();
    assert_eq!(s.checked(), ["b1", "b2"]);
    // The scene is patched away from a document that then stays the same
    // (an undone drag): the patch must not survive.
    assert!(s.scene.translate_nodes(&["b1".to_string()], 50.0, 0.0));
    s.cache.scene_patched(&s.scene, &["b1"]);
    assert_eq!(s.checked(), ["b0", "b2"]);
    assert!(!s.cache.refresh(&s.state, &mut s.scene), "settled again");
}

#[test]
fn opening_a_page_keeps_no_copy_of_its_nodes() {
    let mut state = state(false);
    let mut cache = SceneBuildCache::new();
    let mut scene = LayoutScene::default();
    cache.refresh(&state, &mut scene);
    assert_eq!(cache.kept_nodes(), 0);
    state.commit_history();
    cache.refresh(&state, &mut scene);
    assert_eq!(cache.kept_nodes(), 15);
    let step = state.history.past.back().expect("a step");
    for (kept, history) in cache
        .page
        .roots
        .iter()
        .zip(step.doc.page_children(0).unwrap())
    {
        assert!(Arc::ptr_eq(kept, history), "shared with the undo history");
    }
}

/// Property writes of an agent record no undo step, so nothing else holds
/// the page: it is remembered from the first of them on.
#[test]
fn edits_without_an_undo_step_rebuild_their_own_board() {
    let mut state = state(true);
    let mut cache = SceneBuildCache::new();
    let mut scene = LayoutScene::default();
    cache.refresh(&state, &mut scene);
    assert_eq!(cache.kept_nodes(), 0, "a page someone looks at");
    let mut kept = Vec::new();
    for (step, id) in ["b0-row", "b1-row", "b2-row"].into_iter().enumerate() {
        assert!(state.apply(de_editor_core::EditorCommand::PatchNodeData {
            node_id: NodeId::new(id),
            patch_json: format!(r#"{{"gap":{}}}"#, step + 9),
            page_id: None,
        }));
        assert!(state.history.past.is_empty());
        assert!(cache.refresh(&state, &mut scene));
        assert_eq!(
            scene,
            crate::editor_state_to_active_page_layout_scene(&state)
        );
        kept.push(cache.kept_ids.clone());
    }
    assert_eq!(kept, [vec![], vec!["b0", "b2"], vec!["b0", "b1"]]);
    // Another page is only looked at again.
    state.ui.active_page_index = 1;
    cache.refresh(&state, &mut scene);
    assert_eq!(cache.kept_nodes(), 0);
}

/// Enough boards that a page's first edit lays them out on several threads.
#[test]
fn many_boards_on_threads_equal_the_whole_page() {
    let mut state = state(true);
    let boards = page_nodes(&mut state, 0).clone();
    for copy in 1..12 {
        for mut board in boards.clone() {
            fn rename(node: &mut PenNode, copy: usize) {
                let id = format!("c{copy}-{}", node.id_str());
                node.base_mut().id = id;
                for child in node.children_mut().into_iter().flatten() {
                    rename(child, copy);
                }
            }
            rename(&mut board, copy);
            board.base_mut().y = Some(copy as f64 * 400.0);
            page_nodes(&mut state, 0).push(board);
        }
    }
    let mut s = Session::new(state);
    let kept = s.edit(|state| node(state, 0, "c3-b1-body").base_mut().name = Some("x".into()));
    assert_eq!(kept.len(), 35);
}
