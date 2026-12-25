//! Slots over MCP (#376): declare, list, fill by name in every form,
//! refusals that change nothing, and unique ids after many fills.

use std::collections::BTreeMap;

use de_editor_core::ref_resolve::resolve_refs_for_canvas;
use de_editor_core::{EditorCommand, EditorState, NodeId, PenNodeExt};
use jian_ops_schema::node::PenNode;
use serde_json::{json, Value};

use crate::batch_program_test_support::{binding_id, call_operations, call_operations_best_effort};
use crate::{
    get_component_snapshot, insert_node_snapshot_for, list_components_snapshot,
    update_node_snapshot_for, upsert_component_property_snapshot, McpTool, ToolOutcome,
};

/// The active page holds an instance `c1`; `card` has an `actions` slot
/// that prefers `btn`, whose label is a property.
fn state() -> EditorState {
    let doc = json!({"version":"1.0.0","children":[],"pages":[
        {"id":"p1","name":"Screen","children":[
            {"type":"frame","id":"screen","width":800,"height":600,"layout":"vertical","children":[
                {"type":"ref","id":"c1","ref":"card"}]}]},
        {"id":"p2","name":"Components","children":[
            {"type":"frame","id":"btn","name":"Button","reusable":true,"width":80,"height":32,
             "componentProperties":{"label":{"type":"text",
                "bind":[{"node":"btn-label","field":"content"}]}},
             "children":[{"type":"text","id":"btn-label","content":"Button"}]},
            {"type":"frame","id":"card","name":"Card","reusable":true,"width":300,"height":200,
             "layout":"vertical",
             "componentProperties":{"actions":{"type":"slot",
                "bind":[{"node":"card-actions","field":"children"}]}},
             "children":[
               {"type":"frame","id":"card-actions","layout":"horizontal","slot":["btn"],
                "children":[{"type":"ref","id":"card-ok","ref":"btn"}]},
               {"type":"frame","id":"card-content"}]},
            {"type":"frame","id":"dialog","name":"Dialog","reusable":true,"width":400,"height":300,
             "componentProperties":{"body":{"type":"slot",
                "bind":[{"node":"dialog-body","field":"children"}]}},
             "children":[{"type":"frame","id":"dialog-body"}]}]}
    ]});
    EditorState::from_document(jian_ops_schema::load_str(&doc.to_string()).unwrap().value)
}

fn run(state: &mut EditorState, operations: &str) -> Value {
    let (envelope, command) = call_operations(state, operations);
    let command = command.unwrap_or_else(|| panic!("no command: {envelope}"));
    assert!(state.apply(command), "{envelope}");
    envelope
}

/// The first line error of a refused program.
fn refused(state: &EditorState, operations: &str) -> String {
    let (envelope, command) = call_operations(state, operations);
    assert!(command.is_none(), "{envelope}");
    envelope["errors"][0]["error"]
        .as_str()
        .unwrap_or_else(|| panic!("no error in {envelope}"))
        .to_string()
}

fn args(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// The texts the frame `id` renders.
fn texts(state: &EditorState, id: &str) -> Vec<String> {
    fn collect(value: &Value, out: &mut Vec<String>) {
        out.extend(value["content"].as_str().map(str::to_string));
        for child in value["children"].as_array().into_iter().flatten() {
            collect(child, out);
        }
    }
    let doc = resolve_refs_for_canvas(&state.doc);
    let pages = doc.pages.unwrap();
    let node = de_editor_core::walkers::find_node(&pages[0].children, &NodeId::new(id))
        .unwrap_or_else(|| panic!("{id} renders"));
    let mut out = Vec::new();
    collect(&serde_json::to_value(node).unwrap(), &mut out);
    out
}

fn overrides(state: &EditorState, id: &str) -> Value {
    let node = de_editor_core::walkers::find_node(state.active_children(), &NodeId::new(id));
    match node {
        Some(PenNode::Ref(reference)) => json!(reference.descendants),
        other => panic!("{id}: {other:?}"),
    }
}

#[test]
fn an_inserted_instance_fills_its_slots_by_name() {
    let mut state = state();
    let out = run(
        &mut state,
        r#"c=I("screen",{"type":"ref","ref":"card","slots":{"actions":[{"type":"ref","ref":"btn","props":{"label":"Buy"}},{"type":"text","content":"or"}]}})"#,
    );
    let id = binding_id(&out, "c");
    assert_eq!(texts(&state, &format!("{id}__card-actions")), ["Buy", "or"]);
    // Stored under the frame, in today's form, with ids of its own.
    let stored = overrides(&state, &id);
    let content = &stored["card-actions"]["children"];
    assert_eq!(content[0]["props"]["label"], "Buy");
    assert!(content[0]["id"].as_str().unwrap().starts_with('n'));
    assert!(!stored.to_string().contains("slots"));
    // One undo step takes the instance and its content.
    state.undo();
    assert!(texts(&state, "screen").len() == 1);
}

#[test]
fn a_slot_path_inserts_and_later_lines_reach_the_content() {
    let mut state = state();
    let out = run(
        &mut state,
        "a=I(\"c1/actions\",{type:\"ref\",ref:\"btn\",props:{label:\"One\"}})\n\
         b=I(\"c1/actions\",{type:\"frame\",name:\"Group\",layout:\"horizontal\"})\n\
         t=I(b,{type:\"text\",content:\"Two\"})\n\
         U(a,{props:{label:\"First\"}})",
    );
    assert_eq!(texts(&state, "c1__card-actions"), ["First", "Two"]);
    assert!(binding_id(&out, "a").starts_with("c1/"));
}

#[test]
fn update_replaces_and_null_resets_only_the_named_slots() {
    let mut state = state();
    run(
        &mut state,
        r#"U("c1",{"slots":{"actions":[{"type":"text","content":"A"}]},"name":"Mine"})"#,
    );
    assert_eq!(texts(&state, "c1__card-actions"), ["A"]);
    run(
        &mut state,
        r#"U("c1",{"slots":{"actions":[{"type":"text","content":"B"}]}})"#,
    );
    assert_eq!(texts(&state, "c1__card-actions"), ["B"]);
    run(&mut state, r#"U("c1",{"slots":{"actions":[]}})"#);
    assert!(texts(&state, "c1__card-actions").is_empty());
    run(&mut state, r#"U("c1",{"slots":{"actions":null}})"#);
    assert_eq!(texts(&state, "c1__card-actions"), ["Button"]);
    assert_eq!(overrides(&state, "c1"), Value::Null);
}

#[test]
fn slots_nest_in_slot_content() {
    let mut state = state();
    let out = run(
        &mut state,
        r#"d=I("screen",{"type":"ref","ref":"dialog","slots":{"body":[{"type":"frame","children":[{"type":"ref","id":"inner","ref":"card","slots":{"actions":[{"type":"text","content":"Deep"}]}}]}]}})
more=I(d+"/inner/actions",{"type":"text","content":"Deeper"})"#,
    );
    let id = binding_id(&out, "d");
    assert_eq!(texts(&state, &id), ["Deep", "Deeper"]);
    // `update_node` takes the same path, without the slot name.
    let inner = overrides(&state, &id)["dialog-body"]["children"][0]["children"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let outcome = update_node_snapshot_for(state.clone()).call(&args(&[
        ("nodeId", &format!("{id}/{inner}")),
        (
            "data",
            r#"{"slots":{"actions":[{"type":"text","content":"Again"}]}}"#,
        ),
    ]));
    let ToolOutcome::OkWithCommand(_, command) = outcome else {
        panic!("{outcome:?}");
    };
    assert!(state.apply(command));
    assert_eq!(texts(&state, &id), ["Again"]);
}

#[test]
fn update_node_fills_slots_next_to_other_data() {
    let mut state = state();
    let outcome = update_node_snapshot_for(state.clone()).call(&args(&[
        ("nodeId", "c1"),
        (
            "data",
            r#"{"name":"Checkout","slots":{"actions":[{"type":"ref","ref":"btn"}]}}"#,
        ),
    ]));
    let ToolOutcome::OkWithCommand(_, command) = outcome else {
        panic!("{outcome:?}");
    };
    assert!(state.apply(command));
    let node =
        de_editor_core::walkers::find_node(state.active_children(), &NodeId::new("c1")).unwrap();
    assert_eq!(node.base().name.as_deref(), Some("Checkout"));
    assert!(overrides(&state, "c1")["card-actions"]["children"][0]["id"].is_string());

    let outcome = update_node_snapshot_for(state.clone()).call(&args(&[
        ("nodeId", "c1"),
        ("data", r#"{"slots":{"nope":[]}}"#),
    ]));
    let ToolOutcome::Err(_, message) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(
        message,
        "component card has no slot \"nope\"; slots: actions"
    );
}

#[test]
fn a_master_of_the_same_program_declares_and_takes_slots() {
    let mut state = state();
    let out = run(
        &mut state,
        r#"chip=I(null,{"type":"frame","name":"Chip","reusable":true,"width":40,"height":20})
list=I(null,{"type":"frame","name":"List","reusable":true,"width":200,"height":100,"componentProperties":{"rows":{"type":"slot","bind":[{"node":"rows-frame","field":"children"}]}},"children":[{"type":"frame","id":"rows-frame","slot":["chip"]}]})
one=I("screen",{"type":"ref","ref":"list","slots":{"rows":[{"type":"ref","ref":"chip"}]}})"#,
    );
    let list = binding_id(&out, "list");
    let chip = binding_id(&out, "chip");
    let ToolOutcome::Ok(detail) =
        get_component_snapshot(&state).call(&args(&[("component_id", &list)]))
    else {
        panic!("detail");
    };
    let slots: Value = serde_json::from_str(&detail["slots"]).unwrap();
    assert_eq!(slots[0]["name"], "rows");
    assert_eq!(slots[0]["preferred"], json!([{"id": chip, "name": "Chip"}]));
    let one = overrides(&state, &binding_id(&out, "one"));
    let entry = &one.as_object().unwrap().values().next().unwrap()["children"][0];
    assert_eq!(entry["ref"], chip.as_str());
}

#[test]
fn get_component_and_list_components_show_the_slots() {
    let state = state();
    let ToolOutcome::Ok(detail) =
        get_component_snapshot(&state).call(&args(&[("component_id", "card")]))
    else {
        panic!("detail");
    };
    let slots: Value = serde_json::from_str(&detail["slots"]).unwrap();
    assert_eq!(
        slots,
        json!([{"name":"actions","node":"card-actions",
                "preferred":[{"id":"btn","name":"Button"}],
                "default":[{"id":"card-ok","type":"ref","ref":"btn"}]}])
    );
    let ToolOutcome::Ok(listed) = list_components_snapshot(&state).call(&BTreeMap::new()) else {
        panic!("list");
    };
    assert!(listed["components"].contains("|actions:slot"), "{listed:?}");
    let ToolOutcome::Ok(plain) =
        get_component_snapshot(&state).call(&args(&[("component_id", "btn")]))
    else {
        panic!("detail");
    };
    assert!(!plain.contains_key("slots"));
}

#[test]
fn upsert_component_property_declares_a_slot() {
    let mut state = state();
    let tool = |state: &EditorState, extra: &[(&str, &str)]| {
        let mut all = vec![
            ("component_id", "card"),
            ("name", "content"),
            ("type", "slot"),
        ];
        all.extend_from_slice(extra);
        upsert_component_property_snapshot(state.clone()).call(&args(&all))
    };
    let bind = ("bind", r#"[{"node":"card-content","field":"children"}]"#);
    let outcome = tool(
        &state,
        &[
            bind,
            ("preferred", r#"["btn"]"#),
            ("default", r#"[{"type":"text","content":"Nothing yet"}]"#),
        ],
    );
    let ToolOutcome::OkJsonWithCommand(result, command) = outcome else {
        panic!("{outcome:?}");
    };
    let result: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(result["type"], "slot");
    assert_eq!(result["preferred"], json!(["btn"]));
    assert!(state.apply(command));
    assert_eq!(texts(&state, "c1__card-content"), ["Nothing yet"]);

    let ToolOutcome::Err(_, message) = tool(&state, &[("bind", r#"[]"#)]) else {
        panic!("refused");
    };
    assert!(message.contains("exactly one frame"), "{message}");
}

#[test]
fn refusals_name_the_reason_and_leave_nothing_behind() {
    let state = state();
    let unknown = "component card has no slot \"footer\"; slots: actions";
    assert_eq!(
        refused(
            &state,
            r#"I("screen",{"type":"ref","ref":"card","slots":{"footer":[]}})"#
        ),
        unknown
    );
    assert_eq!(
        refused(&state, r#"I("c1/footer",{"type":"text","content":"x"})"#),
        unknown
    );
    assert!(refused(&state, r#"U("screen",{"slots":{"actions":[]}})"#).contains("instance"));
    assert!(refused(&state, r#"U("c1",{"slots":{"actions":"x"}})"#).contains("array of nodes"));
    assert!(refused(&state, r#"U("c1",{"slots":[]})"#).contains("object of slot name"));
    assert!(
        refused(&state, r#"U("c1",{"props":{"actions":[]}})"#).contains("is a slot"),
        "props does not fill a slot"
    );
    for operations in [
        r#"I("c1/actions",{"type":"ref","ref":"card"})"#,
        r#"I("c1/card-actions",{"type":"ref","ref":"card"})"#,
        r#"U("c1",{"slots":{"actions":[{"type":"ref","ref":"card"}]}})"#,
        r#"I("screen",{"type":"ref","ref":"card","slots":{"actions":[{"type":"ref","ref":"card"}]}})"#,
    ] {
        let message = refused(&state, operations);
        assert!(
            message.contains("contain itself"),
            "{operations}: {message}"
        );
    }
    // Content properties are checked like any inserted instance's.
    assert!(refused(
        &state,
        r#"I("c1/actions",{"type":"ref","ref":"btn","props":{"nope":"x"}})"#
    )
    .contains("label (text)"));
    // Dropping a failed line drops the instance it already inserted.
    let (out, command) = call_operations_best_effort(
        &state,
        "bad=I(\"screen\",{\"type\":\"ref\",\"ref\":\"card\",\"slots\":{\"footer\":[]}})\n\
         good=I(\"screen\",{\"type\":\"text\",\"content\":\"ok\"})",
    );
    let mut state = state;
    assert!(state.apply(command.unwrap()));
    assert_eq!(out["results"].as_array().unwrap().len(), 1, "{out}");
    let screen = &state.active_children()[0];
    assert_eq!(screen.children().unwrap().len(), 2);
}

#[test]
fn tools_that_cannot_fill_slots_say_so() {
    let state = state();
    let data = r#"{"type":"ref","ref":"card","slots":{"actions":[]}}"#;
    let ToolOutcome::Err(_, message) = insert_node_snapshot_for(state.clone())
        .call(&args(&[("parent", "screen"), ("data", data)]))
    else {
        panic!("refused");
    };
    assert!(message.contains("batch_design"), "{message}");
    let copy = r#"{"slots":{"actions":[]}}"#;
    let ToolOutcome::Err(_, message) = crate::reparent_tools::CopyNode.call(&args(&[
        ("sourceId", "c1"),
        ("parent", "screen"),
        ("overrides", copy),
    ])) else {
        panic!("refused");
    };
    assert!(message.contains("cannot fill slots"), "{message}");
    let nested = r#"I("screen",{"type":"ref","ref":"dialog","descendants":{"dialog-body":{"children":[{"type":"ref","ref":"card","slots":{"actions":[]}}]}}})"#;
    assert!(refused(&state, nested).contains("inside descendants"));
}

#[test]
fn many_fills_keep_every_id_unique() {
    let mut state = state();
    for round in 0..5 {
        let fill = format!(
            r#"U("c1",{{"slots":{{"actions":[{{"type":"ref","ref":"btn","id":"same"}},{{"type":"text","id":"same","content":"{round}"}}]}}}})
I("screen",{{"type":"ref","ref":"card","slots":{{"actions":[{{"type":"ref","ref":"btn","id":"same"}}]}}}})
I("c1/actions",{{"type":"ref","ref":"btn"}})"#
        );
        run(&mut state, &fill);
    }
    assert!(
        state.duplicate_ids().is_empty(),
        "{:?}",
        state.duplicate_ids()
    );
    // The host applies the same writes one by one.
    let (_, command) = call_operations(&state, r#"U("c1",{"slots":{"actions":[]}})"#);
    assert!(matches!(command, Some(EditorCommand::ComponentProperty(_))));
}

#[test]
fn a_replacement_and_a_kit_instance_fill_slots_too() {
    let mut state = state();
    let out = run(
        &mut state,
        r#"c=R("c1",{"type":"ref","ref":"card","slots":{"actions":[{"type":"text","content":"New"}]}})"#,
    );
    let id = binding_id(&out, "c");
    assert_eq!(texts(&state, &id), ["New"]);
    let message = refused(
        &state,
        r#"K("shadcn/btn-primary","screen",{"slots":{"icon":[]}})"#,
    );
    assert!(message.contains("has no slot \"icon\""), "{message}");
}

#[test]
fn a_copy_fills_the_slots_it_is_given() {
    let mut state = state();
    let out = run(
        &mut state,
        r#"c=C("c1","screen",{"slots":{"actions":[{"type":"text","content":"Copied"}]}})"#,
    );
    let id = binding_id(&out, "c");
    assert_eq!(texts(&state, &id), ["Copied"]);
    assert_eq!(texts(&state, "c1"), ["Button"]);
    // A copy of a filled instance keeps its own ids, filled again or not.
    run(
        &mut state,
        &format!(
            r#"C("{id}","screen",{{}})
C("{id}","screen",{{"slots":{{"actions":null}}}})"#
        ),
    );
    assert!(
        state.duplicate_ids().is_empty(),
        "{:?}",
        state.duplicate_ids()
    );
    let unknown = refused(&state, r#"C("c1","screen",{"slots":{"nope":[]}})"#);
    assert!(unknown.contains("has no slot \"nope\""), "{unknown}");
}

#[test]
fn slots_on_a_node_that_is_no_instance_are_refused() {
    let state = state();
    for line in [
        r#"I("screen",{"type":"frame","slots":{"actions":[]}})"#,
        r#"C("screen",null,{"slots":{"actions":[]}})"#,
        r#"R("c1",{"type":"frame","children":[{"type":"frame","slots":{"actions":[]}}]})"#,
    ] {
        let message = refused(&state, line);
        assert!(message.contains("only an instance"), "{line}: {message}");
    }
}

#[test]
fn a_slot_named_like_another_node_is_refused_on_the_path() {
    let mut state = state();
    // `actions` is the slot of `card-actions`, and now also a node id.
    let doc = serde_json::to_string(&state.doc)
        .unwrap()
        .replace("card-content", "actions");
    state = EditorState::from_document(jian_ops_schema::load_str(&doc).unwrap().value);
    let message = refused(&state, r#"I("c1/actions",{"type":"text","content":"x"})"#);
    assert!(message.contains("card-actions"), "{message}");
    // The two spellings that say which one they mean work.
    run(
        &mut state,
        r#"U("c1",{"slots":{"actions":[{"type":"text","content":"Slot"}]}})"#,
    );
    run(
        &mut state,
        r#"I("c1/card-actions",{"type":"text","content":"More"})"#,
    );
    assert_eq!(texts(&state, "c1__card-actions"), ["Slot", "More"]);
}

#[test]
fn an_instance_and_its_slots_land_in_one_insert() {
    let mut state = state();
    let lines = |count: usize| -> String {
        (0..count)
            .map(|n| {
                format!(
                    r#"c{n}=I("screen",{{"type":"frame","children":[{{"type":"ref","ref":"card","slots":{{"actions":[{{"type":"ref","ref":"btn","props":{{"label":"B{n}"}}}}]}}}}]}})"#
                ) + "\n"
            })
            .collect()
    };
    let (_, command) = call_operations(&state, &lines(20));
    let Some(EditorCommand::Batch { commands }) = command else {
        panic!("{command:?}");
    };
    assert_eq!(commands.len(), 20, "no second write per slot");
    assert!(state.apply(EditorCommand::Batch { commands }));
    assert!(texts(&state, "screen").contains(&"B19".to_string()));
    assert!(state.duplicate_ids().is_empty());
}

#[test]
fn a_dropped_line_leaves_what_it_would_have_replaced() {
    let mut state = state();
    // The second line redrafts the first, the last updates an instance; both
    // name an unknown slot and are dropped.
    let (out, command) = call_operations_best_effort(
        &state,
        "x=I(\"screen\",{\"type\":\"ref\",\"ref\":\"card\",\"name\":\"Draft\"})\n\
         x=I(\"screen\",{\"type\":\"ref\",\"ref\":\"card\",\"name\":\"Draft\",\"slots\":{\"nope\":[]}})\n\
         U(\"c1\",{\"slots\":{\"actions\":[],\"nope\":[]}})",
    );
    assert_eq!(out["errors"].as_array().unwrap().len(), 2, "{out}");
    assert!(state.apply(command.unwrap()));
    let screen = &state.active_children()[0];
    assert_eq!(screen.children().unwrap().len(), 2);
    assert_eq!(overrides(&state, "c1"), Value::Null);
}

#[test]
fn update_node_reports_the_warnings_of_its_content() {
    let doc = json!({"version":"1.0.0","children":[
        {"type":"ref","id":"c1","ref":"card"},
        {"type":"frame","id":"set","name":"Tag","componentSet":{"axes":{"tone":["a","b"],"size":["s","m"]}},
         "children":[
            {"type":"frame","id":"ta","reusable":true,"variantValues":{"tone":"a","size":"s"}},
            {"type":"frame","id":"tb","reusable":true,"variantValues":{"tone":"b","size":"m"}}]},
        {"type":"frame","id":"card","name":"Card","reusable":true,
         "componentProperties":{"actions":{"type":"slot",
            "bind":[{"node":"hole","field":"children"}]}},
         "children":[{"type":"frame","id":"hole"}]}]});
    let state =
        EditorState::from_document(jian_ops_schema::load_str(&doc.to_string()).unwrap().value);
    let data =
        r#"{"slots":{"actions":[{"type":"ref","ref":"set","variant":{"tone":"a","size":"m"}}]}}"#;
    let outcome = update_node_snapshot_for(state).call(&args(&[("nodeId", "c1"), ("data", data)]));
    let ToolOutcome::OkWithCommand(out, _) = outcome else {
        panic!("{outcome:?}");
    };
    assert!(
        out.get("warnings").is_some_and(|w| w.contains("nearest")),
        "{out:?}"
    );
}

#[test]
fn a_program_of_slot_fills_is_one_undo_step() {
    let mut state = state();
    run(&mut state, r#"c=I("screen",{"type":"ref","ref":"card"})"#);
    let before = state.doc.clone();
    run(
        &mut state,
        r#"U("c1",{"slots":{"actions":[{"type":"text","content":"A"}]}})
I("c1/actions",{"type":"text","content":"B"})
U("n1",{"slots":{"actions":[]}})"#,
    );
    assert_eq!(texts(&state, "c1"), ["A", "B"]);
    state.undo();
    assert_eq!(state.doc, before);
    state.redo();
    assert_eq!(texts(&state, "c1"), ["A", "B"]);
}
