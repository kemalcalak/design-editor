//! Cross-window node paste (#445): copy in one editor state, paste the
//! `nodes/v2` payload into another.

use super::*;
use crate::node_clipboard_marker::NODE_CLIPBOARD_MARKER_HTML;
use jian_ops_schema::PenDocument;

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
        .expect("pastes");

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

#[test]
fn a_master_whose_ids_collide_is_refused_and_nothing_changes() {
    let mut src = source();
    let html = copy(&mut src, &["inst1"]);
    let payload = NodeClipboardPayload::from_html(&html).unwrap().unwrap();
    // No `card` here, but `title` (a node inside the master) is taken.
    let mut dst = state_from(
        r##"{"version":"1.0.0","children":[
          {"type":"rectangle","id":"title","x":0,"y":0,"width":10,"height":10}]}"##,
    );
    let before = all_ids(&dst);
    let revision = dst.revision;

    let mut next_id = 1;
    let error = dst
        .paste_node_payload(payload, &mut next_id, 10.0)
        .expect_err("collision is refused");

    assert!(matches!(error, NodePayloadError::IdCollision { .. }));
    assert_eq!(all_ids(&dst), before);
    assert_eq!(dst.revision, revision);
    assert!(!dst.undo(), "nothing was pushed to history");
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

    let error = src.node_clipboard_html_capped(64).expect_err("over cap");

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
