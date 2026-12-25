//! Slot writes that must show (#376): content for a frame the instance no
//! longer renders is refused, and a new default counts its real level.

use serde_json::{json, Value};

use super::slots::slot_type;
use super::tests_slots::state;
use super::{ComponentPropertyCommand, PropertyUpsert, PropsError, SlotEdit, SlotWrite};
use crate::ref_resolve::resolve_refs_for_canvas;
use crate::{EditorCommand, EditorState, InstanceEdit, NodeId};

fn fill(instance: &str, slot: &str, id: &str) -> ComponentPropertyCommand {
    ComponentPropertyCommand::Slot(SlotWrite {
        node_id: instance.into(),
        slot: slot.into(),
        edit: SlotEdit::Fill(
            serde_json::from_value(json!([{"type":"text","id":id,"content":"New"}])).unwrap(),
        ),
    })
}

fn renders(state: &EditorState, text: &str) -> bool {
    serde_json::to_string(&resolve_refs_for_canvas(&state.doc))
        .unwrap()
        .contains(text)
}

fn edit(state: &mut EditorState, instance: &str, path: &str, edit: InstanceEdit) {
    assert!(state.apply(EditorCommand::EditInstanceDescendant {
        instance_id: NodeId::new(instance),
        path: path.into(),
        edit,
        page_id: None,
    }));
}

fn refused_as_hidden(state: &mut EditorState, instance: &str, slot: &str) {
    let before = state.doc.clone();
    let command = fill(instance, slot, "late");
    let error = state.apply_component_property(&command).unwrap_err();
    assert!(matches!(error, PropsError::SlotHidden { .. }), "{error}");
    assert_eq!(state.doc, before);
    assert_eq!(command.check(state.props_context()), Err(error));
}

#[test]
fn a_slot_of_a_swapped_nested_instance_is_refused() {
    let mut state = state();
    // The panel's `footer` slot lies in `inner`, which now shows a chip.
    edit(
        &mut state,
        "p",
        "inner",
        InstanceEdit::Patch {
            patch_json: r#"{"ref":"chip"}"#.into(),
        },
    );
    refused_as_hidden(&mut state, "p", "footer");
}

#[test]
fn a_slot_below_a_replaced_node_is_refused_and_can_be_reset() {
    let doc = json!({"version":"1.0.0","children":[
        {"type":"frame","id":"card","reusable":true,"width":100,"height":100,
         "componentProperties":{"body":{"type":"slot",
            "bind":[{"node":"hole","field":"children"}]}},
         "children":[{"type":"frame","id":"wrap","children":[{"type":"frame","id":"hole"}]}]},
        {"type":"ref","id":"c1","ref":"card"}]});
    let mut state = EditorState::from_document(serde_json::from_value(doc).unwrap());
    state
        .apply_component_property(&fill("c1", "body", "new"))
        .unwrap();
    assert!(renders(&state, "\"New\""));
    let own: Value = json!({"type":"frame","id":"mine"});
    edit(
        &mut state,
        "c1",
        "wrap",
        InstanceEdit::Replace {
            node: Box::new(serde_json::from_value(own).unwrap()),
        },
    );
    assert!(!renders(&state, "\"New\""));
    let mut again = fill("c1", "body", "new");
    if let ComponentPropertyCommand::Slot(write) = &mut again {
        write.edit = SlotEdit::Reset;
    }
    refused_as_hidden(&mut state, "c1", "body");
    state.apply_component_property(&again).unwrap();
    assert!(!serde_json::to_string(&state.doc)
        .unwrap()
        .contains("\"new\""));
}

#[test]
fn a_new_default_counts_from_the_slot_frame_without_a_bind() {
    std::thread::Builder::new()
        .stack_size(crate::nesting_depth::DOCUMENT_STACK_BYTES)
        .spawn(|| {
            // `hole` sits 80 levels down; 55 more pass the limit of 128.
            let nest = |id: &str, levels: usize, inner: Value| {
                (0..levels).fold(inner, |inner, level| {
                    json!({"type":"frame","id":format!("{id}{level}"),"children":[inner]})
                })
            };
            let body = nest("w", 78, json!({"type":"frame","id":"hole"}));
            let doc = json!({"version":"1.0.0","children":[
                {"type":"frame","id":"card","reusable":true,
                 "componentProperties":{"body":{"type":"slot",
                    "bind":[{"node":"hole","field":"children"}]}},
                 "children":[body]}]});
            let mut state = EditorState::from_document(serde_json::from_value(doc).unwrap());
            let default = nest("d", 54, json!({"type":"frame","id":"leaf"}));
            let command = ComponentPropertyCommand::Upsert(PropertyUpsert {
                component_id: "card".into(),
                name: "body".into(),
                kind: Some(slot_type()),
                default: Some(json!([default])),
                ..PropertyUpsert::default()
            });
            let error = state.apply_component_property(&command).unwrap_err();
            assert!(matches!(error, PropsError::InvalidSlotContent { .. }));
            assert!(crate::nesting_depth::check_document(&state.doc).is_ok());
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn an_exposed_slot_reports_the_content_the_outer_master_set() {
    let mut state = state();
    let panel = state.props_context().master("panel").unwrap().clone();
    let default = |state: &EditorState, master| {
        super::slot_summaries(state.props_context(), master)[0]["default"].clone()
    };
    assert_eq!(default(&state, &panel)[0]["id"], "card-ok");
    // The panel's own `inner` instance brings a chip.
    state
        .apply_component_property(&ComponentPropertyCommand::Slot(SlotWrite {
            node_id: "inner".into(),
            slot: "actions".into(),
            edit: SlotEdit::Fill(
                serde_json::from_value(json!([{"type":"ref","id":"own","ref":"chip"}])).unwrap(),
            ),
        }))
        .unwrap();
    let shown = json!([{"id":"own","type":"ref","ref":"chip"}]);
    assert_eq!(default(&state, &panel), shown);
    let context = state.props_context();
    let footer = super::property_summaries(context, &panel);
    assert_eq!(footer[0].default, Some(shown));
}

#[test]
fn a_slot_of_an_instance_swapped_through_a_property_is_refused() {
    let mut state = state();
    state
        .apply_component_property(&ComponentPropertyCommand::Upsert(PropertyUpsert {
            component_id: "panel".into(),
            name: "kind".into(),
            kind: Some(jian_ops_schema::component_props::ComponentPropertyType::Instance),
            bind: Some(vec![jian_ops_schema::component_props::PropertyBinding {
                node: "inner".into(),
                field: jian_ops_schema::component_props::BindingField::Ref,
            }]),
            ..PropertyUpsert::default()
        }))
        .unwrap();
    state
        .apply_component_property(&ComponentPropertyCommand::SetInstanceProps {
            node_id: "p".into(),
            props: json!({"kind":"chip"}).as_object().unwrap().clone(),
        })
        .unwrap();
    refused_as_hidden(&mut state, "p", "footer");
}
