//! Cross-window node paste (#445): copy in one editor state, paste the
//! `nodes/v2` payload into another.

use super::*;
use crate::id_allocator::{IdAllocError, IdAllocator};
use crate::node_clipboard_marker::NODE_CLIPBOARD_MARKER_HTML;
use crate::walkers;
use jian_ops_schema::PenDocument;
use std::collections::HashSet;

const IMAGE_SRC: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGD4DwABBAEAHnOcQAAAAABJRU5ErkJggg==";

fn state_from(json: &str) -> EditorState {
    let doc: PenDocument = jian_ops_schema::load_str(json)
        .expect("fixture parses")
        .value;
    EditorState::from_document(doc)
}

/// A card master, an instance of it, a rectangle bound to a variable and
/// an image.
fn source() -> EditorState {
    state_from(&format!(
        r##"{{
      "version":"1.0.0",
      "variables":{{"brand":{{"type":"color","value":"#ff0000"}},"unused":{{"type":"color","value":"#00ff00"}}}},
      "children":[
        {{"type":"frame","id":"card","name":"Card","reusable":true,"x":0,"y":0,"width":200,"height":100,
          "children":[{{"type":"text","id":"title","content":"Hello"}}]}},
        {{"type":"ref","id":"inst1","ref":"card","x":300,"y":50,
          "descendants":{{"title":{{"content":"World"}}}}}},
        {{"type":"rectangle","id":"bound","x":0,"y":200,"width":40,"height":40,
          "fill":[{{"type":"solid","color":"$brand"}}]}},
        {{"type":"image","id":"pic","x":0,"y":300,"width":10,"height":10,"src":"{IMAGE_SRC}"}}
      ]}}"##
    ))
}

fn copy(state: &mut EditorState, ids: &[&str]) -> String {
    state.selection.set = ids.iter().map(|id| NodeId::new(*id)).collect();
    assert!(state.copy_selected());
    state.node_clipboard_html().expect("payload written")
}

fn target() -> EditorState {
    state_from(
        r##"{"version":"1.0.0","children":[
          {"type":"rectangle","id":"local","x":0,"y":0,"width":10,"height":10}]}"##,
    )
}

fn all_ids(state: &EditorState) -> Vec<String> {
    let mut ids: Vec<String> = state
        .collect_node_ids()
        .into_iter()
        .map(|id| id.as_str().to_string())
        .collect();
    ids.sort();
    ids
}

#[test]
fn copy_then_paste_into_another_state_lands_the_nodes_with_fresh_ids() {
    let mut src = source();
    let html = copy(&mut src, &["inst1", "bound", "pic"]);
    let payload = NodeClipboardPayload::from_html(&html)
        .expect("decodes")
        .expect("holds a payload");
    assert_eq!(payload.nodes().len(), 3);

    let mut dst = target();
    let mut next_id = 1;
    let ids = dst
        .paste_node_payload(payload, &mut next_id, 10.0)
        .expect("pastes")
        .ids;

    assert_eq!(ids.len(), 3);
    for id in &ids {
        assert!(
            !["inst1", "bound", "pic"].contains(&id.as_str()),
            "fresh id"
        );
    }
    let pasted: Vec<&PenNode> = ids
        .iter()
        .filter_map(|id| walkers::find_node(dst.active_children(), id))
        .collect();
    assert_eq!(pasted.len(), 3);
    // The instance keeps its component and its override.
    let PenNode::Ref(instance) = pasted[0] else {
        panic!("first pasted node is the instance");
    };
    assert_eq!(instance.target, "card");
    assert!(instance.descendants.is_some());
    // The image keeps its pixels.
    let PenNode::Image(image) = pasted[2] else {
        panic!("third pasted node is the image");
    };
    assert_eq!(image.src.as_ref(), IMAGE_SRC);
    // The master landed (once, original id) and no id is duplicated.
    assert!(dst.components_page_master("card").is_some());
    let ids = all_ids(&dst);
    let mut deduped = ids.clone();
    deduped.dedup();
    assert_eq!(ids, deduped);
    // Only the variable the nodes use came along.
    let variables = dst.doc.variables.as_ref().expect("variables merged");
    assert!(variables.contains_key("brand"));
    assert!(!variables.contains_key("unused"));
    // The component registry knows the merged master.
    assert!(dst.components.find_by_name("Card").is_some());
}

#[test]
fn the_paste_is_one_undo_step_that_removes_nodes_master_and_variables() {
    let mut src = source();
    let html = copy(&mut src, &["inst1", "bound"]);
    let payload = NodeClipboardPayload::from_html(&html).unwrap().unwrap();
    let mut dst = target();
    let before = all_ids(&dst);

    let mut next_id = 1;
    dst.paste_node_payload(payload, &mut next_id, 10.0).unwrap();
    assert!(dst.undo());

    assert_eq!(all_ids(&dst), before);
    assert!(dst.doc.variables.as_ref().is_none_or(|v| v.is_empty()));
}

#[test]
fn local_masters_and_variables_are_never_overwritten() {
    let mut src = source();
    let html = copy(&mut src, &["inst1", "bound"]);
    let payload = NodeClipboardPayload::from_html(&html).unwrap().unwrap();
    let mut dst = state_from(
        r##"{"version":"1.0.0",
          "variables":{"brand":{"type":"color","value":"#0000ff"}},
          "children":[{"type":"frame","id":"card","name":"Local card","reusable":true,
            "x":0,"y":0,"width":50,"height":50,"children":[]}]}"##,
    );

    let mut next_id = 1;
    dst.paste_node_payload(payload, &mut next_id, 10.0).unwrap();

    let local = walkers::find_node(dst.active_children(), &NodeId::new("card")).unwrap();
    assert_eq!(local.base().name.as_deref(), Some("Local card"));
    let brand = serde_json::to_value(&dst.doc.variables.as_ref().unwrap()["brand"]).unwrap();
    assert_eq!(brand["value"], "#0000ff");
}

/// The payload for the instance `inst1` of `source()`.
fn instance_payload() -> NodeClipboardPayload {
    let mut src = source();
    let html = copy(&mut src, &["inst1"]);
    NodeClipboardPayload::from_html(&html).unwrap().unwrap()
}

fn pasted_instance(
    state: &EditorState,
    ids: &[NodeId],
) -> jian_ops_schema::node::ref_node::RefNode {
    let PenNode::Ref(instance) = walkers::find_node(state.active_children(), &ids[0]).unwrap()
    else {
        panic!("the pasted node is an instance");
    };
    instance.clone()
}

#[test]
fn a_master_id_held_by_a_plain_node_is_reminted_and_the_pasted_refs_follow() {
    // `card` is a plain rectangle here and `title` another plain node, so
    // neither the master's root nor its child id may be used as they are.
    let mut dst = state_from(
        r##"{"version":"1.0.0","children":[
          {"type":"rectangle","id":"card","x":0,"y":0,"width":10,"height":10},
          {"type":"rectangle","id":"title","x":0,"y":0,"width":10,"height":10}]}"##,
    );
    let mut next_id = 1;
    let ids = dst
        .paste_node_payload(instance_payload(), &mut next_id, 10.0)
        .expect("pastes")
        .ids;

    let instance = pasted_instance(&dst, &ids);
    assert_ne!(instance.target, "card", "the ref follows the new master id");
    let master = dst
        .components_page_master(&instance.target)
        .expect("the reminted master is on the Components page");
    let child_ids: Vec<String> = master
        .children()
        .unwrap()
        .iter()
        .map(|c| c.id_str().to_string())
        .collect();
    // The override key follows the master's re-minted child.
    let overrides = instance.descendants.expect("override kept");
    let keys: Vec<&String> = overrides.keys().collect();
    assert_eq!(keys, vec![&child_ids[0]]);
    assert_ne!(child_ids[0], "title");
    // The local nodes are untouched and the component is registered.
    assert!(walkers::find_node(dst.active_children(), &NodeId::new("card")).is_some());
    assert!(dst
        .components
        .find_by_id(&NodeId::new(instance.target.clone()))
        .is_some());
    assert_no_duplicate_ids(&dst);
}

#[test]
fn a_registered_master_with_the_same_id_is_the_documents_own() {
    let mut dst = state_from(
        r##"{"version":"1.0.0","children":[
          {"type":"frame","id":"card","name":"Card","reusable":true,"x":50,"y":60,
           "width":200,"height":100,
           "children":[{"type":"text","id":"title","content":"Hello"}]}]}"##,
    );
    let mut next_id = 1;
    let ids = dst
        .paste_node_payload(instance_payload(), &mut next_id, 10.0)
        .unwrap()
        .ids;

    assert_eq!(pasted_instance(&dst, &ids).target, "card");
    assert!(
        dst.components_page_master("card").is_none(),
        "no copy merged"
    );
    assert_no_duplicate_ids(&dst);
}

#[test]
fn an_unrelated_component_with_the_same_id_does_not_capture_the_instance() {
    // Sequential ids repeat across processes: this `card` is another
    // component entirely.
    let mut dst = state_from(
        r##"{"version":"1.0.0","children":[
          {"type":"frame","id":"card","name":"Mine","reusable":true,"x":0,"y":0,
           "width":5,"height":5,"children":[]}]}"##,
    );
    let mut next_id = 1;
    let ids = dst
        .paste_node_payload(instance_payload(), &mut next_id, 10.0)
        .unwrap()
        .ids;

    let target = pasted_instance(&dst, &ids).target;
    assert_ne!(target, "card", "binds to the re-minted payload master");
    let master = dst.components_page_master(&target).expect("merged");
    assert_eq!(master.base().name.as_deref(), Some("Card"));
    let local = walkers::find_node(dst.active_children(), &NodeId::new("card")).unwrap();
    assert_eq!(local.base().name.as_deref(), Some("Mine"));
    assert_no_duplicate_ids(&dst);
}

#[test]
fn a_failed_cut_restores_the_clipboard_and_its_generation() {
    let mut state = state_from(
        r##"{"version":"1.0.0","children":[
          {"type":"rectangle","id":"a","x":0,"y":0,"width":4,"height":4},
          {"type":"rectangle","id":"locked","locked":true,"x":9,"y":0,"width":4,"height":4}]}"##,
    );
    state.selection.set = vec![NodeId::new("a")];
    assert!(state.copy_selected());
    let generation = state.clipboard_generation;
    state.selection.set = vec![NodeId::new("locked")];

    assert!(!state.cut_selected(), "a locked node cannot be cut");

    assert_eq!(state.clipboard.len(), 1);
    assert_eq!(state.clipboard[0].id_str(), "a");
    assert_eq!(state.clipboard_generation, generation);
}

#[test]
fn themes_of_a_variable_kept_local_are_not_merged() {
    let mut src = state_from(
        r##"{"version":"1.0.0","themes":{"Mode":["light","dark"]},
          "variables":{"bg":{"type":"color","value":[
            {"value":"#fff","theme":{"Mode":"light"}},{"value":"#000","theme":{"Mode":"dark"}}]}},
          "children":[{"type":"rectangle","id":"r","x":0,"y":0,"width":4,"height":4,
            "fill":[{"type":"solid","color":"$bg"}]}]}"##,
    );
    let html = copy(&mut src, &["r"]);
    let payload = NodeClipboardPayload::from_html(&html).unwrap().unwrap();
    let mut dst = state_from(
        r##"{"version":"1.0.0","variables":{"bg":{"type":"color","value":"#123456"}},
          "children":[]}"##,
    );
    let mut next_id = 1;
    dst.paste_node_payload(payload, &mut next_id, 10.0).unwrap();
    assert!(dst.doc.themes.as_ref().is_none_or(|t| t.is_empty()));
}

#[test]
fn nested_refs_inside_merged_masters_follow_a_reminted_master() {
    let mut src = state_from(
        r##"{"version":"1.0.0","children":[
          {"type":"frame","id":"icon","name":"Icon","reusable":true,"x":0,"y":0,"width":8,"height":8,"children":[]},
          {"type":"frame","id":"card","name":"Card","reusable":true,"x":0,"y":0,"width":9,"height":9,
           "children":[{"type":"ref","id":"inner","ref":"icon"}]},
          {"type":"ref","id":"inst","ref":"card"}]}"##,
    );
    let html = copy(&mut src, &["inst"]);
    let payload = NodeClipboardPayload::from_html(&html).unwrap().unwrap();
    // `icon` is taken by a plain node: only it must be reminted.
    let mut dst = state_from(
        r##"{"version":"1.0.0","children":[
          {"type":"rectangle","id":"icon","x":0,"y":0,"width":1,"height":1}]}"##,
    );
    let mut next_id = 1;
    let ids = dst
        .paste_node_payload(payload, &mut next_id, 10.0)
        .unwrap()
        .ids;

    let card = dst
        .components_page_master(&pasted_instance(&dst, &ids).target)
        .unwrap();
    let PenNode::Ref(inner) = &card.children().unwrap()[0] else {
        panic!("the master keeps its nested instance");
    };
    assert_ne!(inner.target, "icon");
    assert!(dst.components_page_master(&inner.target).is_some());
    assert_no_duplicate_ids(&dst);
}

fn assert_no_duplicate_ids(state: &EditorState) {
    assert!(
        state.duplicate_ids().is_empty(),
        "duplicate ids: {:?}",
        state.duplicate_ids()
    );
}

/// Allocator that fails after `left` successful ids.
struct FailsAfter {
    inner: crate::id_allocator::SequentialIdAllocator,
    left: usize,
}

impl IdAllocator for FailsAfter {
    fn allocate(&mut self, taken: &mut HashSet<NodeId>) -> Result<NodeId, IdAllocError> {
        if self.left == 0 {
            return Err(IdAllocError::CounterExhausted);
        }
        self.left -= 1;
        self.inner.allocate(taken)
    }
}

#[test]
fn a_failure_at_any_point_restores_document_history_and_clipboard() {
    let mut saw_failure = false;
    for left in 0..8 {
        let mut dst = target();
        dst.clipboard = vec![crate::test_support::rect("keep", "K", 0.0, 0.0, 1.0, 1.0)];
        dst.clipboard_generation = 7;
        let doc_before = serde_json::to_string(&dst.doc).unwrap();
        let revision = dst.revision;
        let mut allocator = FailsAfter {
            inner: crate::id_allocator::SequentialIdAllocator::for_document(&dst.doc, 1).unwrap(),
            left,
        };

        let result =
            dst.paste_node_payload_with_allocator(instance_payload(), &mut allocator, 10.0);

        if result.is_ok() {
            continue;
        }
        saw_failure = true;
        assert_eq!(serde_json::to_string(&dst.doc).unwrap(), doc_before);
        assert_eq!(dst.revision, revision);
        assert!(!dst.undo(), "no history entry after a failed paste");
        assert_eq!(dst.clipboard.len(), 1);
        assert_eq!(dst.clipboard[0].id_str(), "keep");
        assert_eq!(dst.clipboard_generation, 7);
        assert!(dst.components.find_by_id(&NodeId::new("card")).is_none());
        assert!(dst.doc.pages.is_none(), "the Components page is gone again");
    }
    assert!(saw_failure, "some allocation budget must fail mid-paste");
}

#[test]
fn a_paste_after_an_own_newer_copy_uses_the_in_process_buffer() {
    // Cmd+C wrote the payload...
    let mut state = source();
    let html = copy(&mut state, &["bound"]);
    let payload = NodeClipboardPayload::from_html(&html).unwrap().unwrap();
    assert!(state.prefers_in_process_clipboard(&payload));
    // ...then another copy (MCP `copy_selected`) replaced the buffer.
    state.selection.set = vec![NodeId::new("pic")];
    assert!(state.copy_selected());
    assert!(state.prefers_in_process_clipboard(&payload));
}

#[test]
fn another_window_of_this_process_or_another_process_pastes_the_payload() {
    let mut window_a = source();
    let html = copy(&mut window_a, &["bound"]);
    let payload = NodeClipboardPayload::from_html(&html).unwrap().unwrap();

    // Another window, empty buffer.
    let window_b = target();
    assert!(!window_b.prefers_in_process_clipboard(&payload));
    // Another window whose own copy is older than the payload.
    let mut stale = target();
    stale.clipboard = vec![crate::test_support::rect("old", "Old", 0.0, 0.0, 1.0, 1.0)];
    stale.clipboard_generation = payload.source.generation - 1;
    assert!(!stale.prefers_in_process_clipboard(&payload));

    // Another process: same nodes, different source token.
    let other_process = window_a
        .node_clipboard_html_with(
            MAX_NODE_PAYLOAD_BYTES,
            PayloadSource {
                process: process_token() ^ 2,
                generation: 1,
            },
        )
        .unwrap();
    let foreign = NodeClipboardPayload::from_html(&other_process)
        .unwrap()
        .unwrap();
    assert!(!window_a.prefers_in_process_clipboard(&foreign));
}

#[test]
fn a_variable_of_another_type_keeps_the_local_one_and_is_reported() {
    let mut src = source();
    let html = copy(&mut src, &["bound"]);
    let payload = NodeClipboardPayload::from_html(&html).unwrap().unwrap();
    let mut dst = state_from(
        r##"{"version":"1.0.0","variables":{"brand":{"type":"number","value":4}},
          "children":[]}"##,
    );

    let mut next_id = 1;
    let outcome = dst.paste_node_payload(payload, &mut next_id, 10.0).unwrap();

    assert_eq!(outcome.variable_conflicts, vec!["brand".to_string()]);
    let brand = serde_json::to_value(&dst.doc.variables.as_ref().unwrap()["brand"]).unwrap();
    assert_eq!(brand["type"], "number");
}

#[test]
fn themed_variables_bring_their_theme_axes() {
    let mut src = state_from(
        r##"{"version":"1.0.0",
          "themes":{"Mode":["light","dark"],"Unused":["a"]},
          "variables":{"bg":{"type":"color","value":[
            {"value":"#ffffff","theme":{"Mode":"light"}},
            {"value":"#000000","theme":{"Mode":"dark"}}]}},
          "children":[{"type":"rectangle","id":"r","x":0,"y":0,"width":4,"height":4,
            "fill":[{"type":"solid","color":"$bg"}]}]}"##,
    );
    let html = copy(&mut src, &["r"]);
    let payload = NodeClipboardPayload::from_html(&html).unwrap().unwrap();

    // A document without the axis gets it whole, in order.
    let mut bare = target();
    let mut next_id = 1;
    bare.paste_node_payload(payload, &mut next_id, 10.0)
        .unwrap();
    let themes = bare.doc.themes.as_ref().unwrap();
    assert_eq!(
        themes["Mode"],
        vec!["light".to_string(), "dark".to_string()]
    );
    assert!(!themes.contains_key("Unused"));

    // A document with the axis gets the missing names appended.
    let payload = NodeClipboardPayload::from_html(&html).unwrap().unwrap();
    let mut partial =
        state_from(r##"{"version":"1.0.0","themes":{"Mode":["light"]},"children":[]}"##);
    partial
        .paste_node_payload(payload, &mut next_id, 10.0)
        .unwrap();
    assert_eq!(
        partial.doc.themes.as_ref().unwrap()["Mode"],
        vec!["light".to_string(), "dark".to_string()]
    );
}

#[test]
fn instance_owned_ids_stay_unique_after_pasting_the_same_instance_twice() {
    let mut src = state_from(
        r##"{"version":"1.0.0","children":[
          {"type":"frame","id":"card","name":"Card","reusable":true,"x":0,"y":0,"width":9,"height":9,
           "children":[{"type":"text","id":"title","content":"T"}]},
          {"type":"ref","id":"inst","ref":"card",
           "descendants":{"title":{"type":"text","id":"owned","content":"Own"}}}]}"##,
    );
    let html = copy(&mut src, &["inst"]);
    let mut dst = target();
    let mut next_id = 1;
    for _ in 0..2 {
        let payload = NodeClipboardPayload::from_html(&html).unwrap().unwrap();
        dst.paste_node_payload(payload, &mut next_id, 10.0).unwrap();
    }
    assert_no_duplicate_ids(&dst);
    // Both copies exist: 2 instances + master + local.
    assert!(dst.collect_node_ids().len() >= 5);
}

#[test]
fn v1_markers_and_other_html_carry_no_payload() {
    assert!(NodeClipboardPayload::from_html(NODE_CLIPBOARD_MARKER_HTML)
        .unwrap()
        .is_none());
    assert!(NodeClipboardPayload::from_html("<p>hi</p>")
        .unwrap()
        .is_none());
    assert!(NodeClipboardPayload::from_html("").unwrap().is_none());
}

#[test]
fn a_damaged_payload_is_an_error_not_a_panic() {
    let bad_base64 = r#"<span data-design-editor="nodes/v2" data-nodes="!!!"></span>"#;
    assert!(matches!(
        NodeClipboardPayload::from_html(bad_base64),
        Err(NodePayloadError::Base64(_))
    ));
    let not_json = format!(
        r#"<span data-design-editor="nodes/v2" data-nodes="{}"></span>"#,
        STANDARD.encode("not json")
    );
    assert!(matches!(
        NodeClipboardPayload::from_html(&not_json),
        Err(NodePayloadError::Decode(_))
    ));
}

#[test]
fn a_copy_over_the_cap_writes_no_payload() {
    let mut src = source();
    src.selection.set = vec![NodeId::new("pic")];
    assert!(src.copy_selected());

    let error = src
        .node_clipboard_html_with(64, src.clipboard_source())
        .expect_err("over cap");

    assert!(matches!(error, NodePayloadError::TooLarge { cap: 64, .. }));
    // The in-process clipboard is untouched, so in-process paste works.
    assert_eq!(src.clipboard.len(), 1);
}

#[test]
fn nothing_copied_writes_no_payload() {
    assert!(matches!(
        source().node_clipboard_html(),
        Err(NodePayloadError::NothingCopied)
    ));
}

/// Cmd+C cost on a large selection. Run with
/// `cargo test --release -p de-editor-core node_clipboard_payload_tests::copy_cost -- --ignored --nocapture`.
#[test]
#[ignore = "timing probe; prints the Cmd+C serialization time"]
fn copy_cost_for_two_thousand_nodes() {
    let mut children = String::new();
    for i in 0..2000 {
        if i > 0 {
            children.push(',');
        }
        children.push_str(&format!(
            r##"{{"type":"frame","id":"f{i}","name":"Row {i}","x":{x},"y":{y},"width":120,"height":40,
              "fill":[{{"type":"solid","color":"#336699"}}],
              "children":[{{"type":"text","id":"t{i}","content":"Item {i}","fontSize":14}}]}}"##,
            x = (i % 20) * 130,
            y = (i / 20) * 50
        ));
    }
    let mut state = state_from(&format!(r#"{{"version":"1.0.0","children":[{children}]}}"#));
    let selection: Vec<NodeId> = (0..2000).map(|i| NodeId::new(format!("f{i}"))).collect();
    state.selection.set = selection;

    let started = std::time::Instant::now();
    assert!(state.copy_selected());
    let copied = started.elapsed();
    let started = std::time::Instant::now();
    let html = state.node_clipboard_html().expect("payload");
    let serialized = started.elapsed();
    let started = std::time::Instant::now();
    let payload = NodeClipboardPayload::from_html(&html).unwrap().unwrap();
    let decoded = started.elapsed();
    println!(
        "2000 frames + 2000 texts: copy_selected {copied:?}, payload {serialized:?} ({} KiB), decode {decoded:?}, nodes {}",
        html.len() / 1024,
        payload.nodes().len()
    );
}

#[test]
fn an_oversize_image_bails_on_the_cheap_floor_before_serializing() {
    let mut src = source();
    src.selection.set = vec![NodeId::new("pic")];
    assert!(src.copy_selected());

    let error = src
        .node_clipboard_html_with(100, src.clipboard_source())
        .expect_err("over cap");

    // The reported size is the floor (24 bytes + the image source, as
    // base64), not a serialized length, which would be larger.
    let NodePayloadError::TooLarge { bytes, .. } = error else {
        panic!("expected TooLarge, got {error:?}");
    };
    assert_eq!(bytes, (24 + IMAGE_SRC.len()).div_ceil(3) * 4);
}

/// A scaled-down guard for the Cmd+C cost: far under a second even in a
/// debug build (release: ~7 ms for 4000 nodes, see the probe above).
#[test]
fn a_few_hundred_nodes_copy_quickly_and_stay_under_the_cap() {
    let rows: Vec<String> = (0..300)
        .map(|i| {
            format!(
                r##"{{"type":"frame","id":"f{i}","x":0,"y":{y},"width":120,"height":40,
                  "children":[{{"type":"text","id":"t{i}","content":"Item {i}"}}]}}"##,
                y = i * 50
            )
        })
        .collect();
    let mut state = state_from(&format!(
        r#"{{"version":"1.0.0","children":[{}]}}"#,
        rows.join(",")
    ));
    state.selection.set = (0..300).map(|i| NodeId::new(format!("f{i}"))).collect();
    assert!(state.copy_selected());

    let started = std::time::Instant::now();
    let html = state.node_clipboard_html().expect("payload");

    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    assert!(html.len() < MAX_NODE_PAYLOAD_BYTES / 20);
}
