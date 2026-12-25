//! Values a file holds only as an assignment: they are shown, and set on the
//! instance.

use super::test_support::*;
use super::tests::*;
use crate::common::FigLayoutMode;
use crate::component_links::LinkMode;
use crate::figma_types::FigGuid;
use crate::kiwi::FigValue;
use de_editor_core::PenNodeExt;
use jian_ops_schema::node::PenNode;
use serde_json::{json, Value};

/// The text of every text layer under the layer `name`, as it was expanded.
pub(super) fn texts(nodes: &[FigValue], name: &str) -> Vec<String> {
    fn walk(node: &PenNode, out: &mut Vec<String>) {
        if let PenNode::Text(text) = node {
            let content = serde_json::to_value(&text.content).expect("serializes");
            out.push(match content {
                Value::String(text) => text,
                runs => runs[0]["text"].as_str().unwrap_or_default().to_string(),
            });
        }
        for child in node.children().into_iter().flatten() {
            walk(child, out);
        }
    }
    let flat = import(nodes, FigLayoutMode::DesignEditor, LinkMode::Flat);
    let mut out = Vec::new();
    walk(find(&flat.document, name), &mut out);
    out.sort();
    out
}

#[test]
fn an_assigned_value_is_shown_in_every_form() {
    for value in [Set::Text("Save"), Set::VarText("Save")] {
        let mut nodes = kit("NONE");
        nodes.push(button(
            110,
            "Use",
            vec![],
            vec![assignments(&[
                (TEXT_DEF, value),
                (BADGE_DEF, Set::Bool(true)),
                (SHOW_DEF, Set::Bool(false)),
            ])],
        ));
        let nodes = document(nodes);
        assert_eq!(texts(&nodes, "Use"), ["New", "Save"]);
        let import = linked(&nodes);
        assert_eq!(
            props(&import.document, "Use"),
            json!({"Label": "Save", "Badge": true, "Show icon": false})
        );
        assert!(
            !import.warnings.iter().any(|w| w.contains("instance(s)")),
            "{:?}",
            import.warnings
        );
    }
}

#[test]
fn an_override_of_the_layer_wins_over_the_value() {
    let mut nodes = kit("NONE");
    nodes.push(button(
        110,
        "Use",
        vec![
            over(&[LABEL], vec![("textData", characters("Own"))]),
            over(&[BADGE], vec![("visible", FigValue::Bool(false))]),
        ],
        vec![assignments(&[
            (TEXT_DEF, Set::Text("Save")),
            (BADGE_DEF, Set::Bool(true)),
        ])],
    ));
    let nodes = document(nodes);
    assert_eq!(texts(&nodes, "Use"), ["Own"]);
    linked(&nodes);
}

/// The master's nested button is set to "OK", the instance's to "Cancel".
#[test]
fn a_value_of_a_nested_instance_is_shown() {
    for value in [Set::Text("Cancel"), Set::VarText("Cancel")] {
        let mut nodes = card(
            vec![definition(950, "Title", "TEXT", vec![])],
            vec![assignments(&[(TEXT_DEF, Set::Text("OK"))])],
            vec![],
        );
        nodes.push(card_instance(
            "Card use",
            vec![over(&[71], vec![assignments(&[(TEXT_DEF, value)])])],
            vec![assignments(&[(950, Set::Text("Hello"))])],
        ));
        let nodes = document(nodes);
        assert_eq!(texts(&nodes, "Card"), ["OK", "Title"]);
        assert_eq!(texts(&nodes, "Card use"), ["Cancel", "Hello"]);
        let import = linked(&nodes);
        assert_eq!(props(&import.document, "Action"), json!({"Label": "OK"}));
        let action = find(&import.document, "Action").id_str();
        let use_ = instance(&import.document, "Card use");
        assert_eq!(
            props(&import.document, "Card use"),
            json!({"Title": "Hello"})
        );
        assert_eq!(
            use_.descendants.as_ref().expect("a nested value")[action]["props"],
            json!({"Label": "Cancel"})
        );
    }
}

/// The nested button's label is the card's "Action label".
#[test]
fn a_value_of_the_surrounding_component_reaches_the_nested_layer() {
    let mut nodes = card(
        vec![
            definition(950, "Title", "TEXT", vec![]),
            definition(
                951,
                "Action label",
                "TEXT",
                vec![(
                    "initialValue",
                    obj(vec![("textValue", characters("Start"))]),
                )],
            ),
        ],
        vec![assignments(&[(TEXT_DEF, Set::Outer(951))])],
        vec![],
    );
    nodes.push(card_instance(
        "Card use",
        vec![],
        vec![assignments(&[(951, Set::VarText("Go"))])],
    ));
    let nodes = document(nodes);
    assert_eq!(texts(&nodes, "Card"), ["Start", "Title"]);
    assert_eq!(texts(&nodes, "Card use"), ["Go", "Title"]);
    let import = linked(&nodes);
    assert_eq!(
        properties(&import.document, "Card")["Action label"].default,
        Some(json!("Start"))
    );
    assert_eq!(
        props(&import.document, "Card use"),
        json!({"Action label": "Go"})
    );
}

/// Every variant has its own layer for the set's definition; the value goes
/// to the one of the variant shown.
#[test]
fn a_value_of_a_set_reaches_the_layer_of_the_shown_variant() {
    for (component, order) in [(41, 0), (51, 1)] {
        let mut nodes = variants();
        nodes.push(layer(
            "INSTANCE",
            60,
            1,
            9 + order,
            "Use",
            vec![
                ("size", size(80.0, 20.0)),
                ("transform", at(300.0, 0.0)),
                instance_of(component, vec![]),
                assignments(&[(930, Set::Text("Hello"))]),
            ],
        ));
        let nodes = document(nodes);
        assert_eq!(texts(&nodes, "Use"), ["Hello"]);
        let import = linked(&nodes);
        assert_eq!(props(&import.document, "Use"), json!({"Text": "Hello"}));
    }
}

/// The file's own overrides may number the component's layers privately; the
/// values must not disturb how those are matched.
#[test]
fn values_leave_the_numbering_of_other_overrides_alone() {
    let private = |local: u32| {
        obj(vec![
            ("sessionID", FigValue::Uint(7)),
            ("localID", FigValue::Uint(local)),
        ])
    };
    let derived = |local: u32, width: f32, height: f32, x: f32| {
        let path = obj(vec![("guids", FigValue::Array(vec![private(local)]))]);
        obj(vec![
            ("guidPath", path),
            ("size", size(width, height)),
            ("transform", at(x, 8.0)),
        ])
    };
    let resolve = |values: Fields| {
        let mut fields = vec![(
            "derivedSymbolData",
            FigValue::Array(vec![
                derived(1, 60.0, 16.0, 14.0),
                derived(2, 16.0, 16.0, 90.0),
            ]),
        )];
        fields.extend(values);
        let mut nodes = kit("NONE");
        nodes.push(button(110, "Use", vec![], fields));
        let nodes = document(nodes);
        let flat = import(&nodes, FigLayoutMode::Preserve, LinkMode::Flat);
        let children = find(&flat.document, "Use").children().expect("layers");
        children
            .iter()
            .map(|child| (child.base().name.clone(), child.base().x))
            .collect::<Vec<_>>()
    };
    let plain = resolve(vec![]);
    assert_eq!(
        plain,
        resolve(vec![assignments(&[(TEXT_DEF, Set::Text("Save"))])])
    );
}

#[test]
fn deleted_definitions_and_references_do_nothing() {
    let gone = || ("isDeleted", FigValue::Bool(true));
    // Once the reference is deleted, once the definition.
    for deleted_reference in [true, false] {
        let mut nodes = kit("NONE");
        for node in &mut nodes {
            let guid = node.get("guid").and_then(FigGuid::from_value);
            let key = match guid.map(|guid| guid.local_id) {
                Some(LABEL) if deleted_reference => "componentPropRefs",
                Some(BUTTON) if !deleted_reference => "componentPropDefs",
                _ => continue,
            };
            let records = node.get_array_mut(key).expect("records");
            let (key, value) = gone();
            records[0].set(key, value);
        }
        nodes.push(button(
            110,
            "Use",
            vec![],
            vec![assignments(&[(TEXT_DEF, Set::Text("Save"))])],
        ));
        let nodes = document(nodes);
        assert_eq!(texts(&nodes, "Use"), ["Button"]);
        let import = linked(&nodes);
        let declared = properties(&import.document, "Button");
        assert!(!declared.contains_key("Label"), "{declared:?}");
        assert_eq!(props(&import.document, "Use"), json!(null));
        assert!(
            !import
                .warnings
                .iter()
                .any(|w| w.contains("after its layer")),
            "{:?}",
            import.warnings
        );
    }
}

/// A nested chip swapped to the other variant.
#[test]
fn a_nested_swap_to_another_variant_takes_its_values() {
    let mut nodes = variants();
    nodes.push(layer(
        "SYMBOL",
        70,
        1,
        70,
        "Card",
        vec![
            ("size", size(160.0, 60.0)),
            ("transform", at(0.0, 200.0)),
            definitions(vec![definition(950, "Title", "TEXT", vec![])]),
        ],
    ));
    nodes.push(layer(
        "INSTANCE",
        71,
        70,
        0,
        "Inner chip",
        vec![
            ("size", size(80.0, 20.0)),
            ("transform", at(10.0, 10.0)),
            instance_of(41, vec![]),
        ],
    ));
    let mut title = label("Title");
    title.push(refs(&[(950, "TEXT_DATA")]));
    nodes.push(layer("TEXT", 72, 70, 1, "Title", title));
    nodes.push(card_instance(
        "Card use",
        vec![over(&[71], vec![("overriddenSymbolID", guid(51))])],
        vec![],
    ));
    let import = linked(&document(nodes));
    instance(&import.document, "Card use");
    let doc = &import.document;
    let master = match find(doc, "Card") {
        PenNode::Frame(frame) => frame.clone(),
        other => panic!("{other:?}"),
    };
    let PenNode::Ref(inner) = &master.children.as_ref().expect("layers")[1] else {
        panic!("{:?}", master.children);
    };
    let inner = serde_json::to_value(PenNode::Ref(inner.clone())).expect("serializes");
    let patches = instance(doc, "Card use").descendants.as_ref();
    let patches: serde_json::Map<String, Value> =
        patches.expect("the swap").clone().into_iter().collect();
    let shown = de_editor_core::instance_descendants::apply_entry(&inner, Some(&patches));
    assert_eq!(shown["variant"], json!({"Size": "Small", "State": "On"}));
}

/// A component that holds instances of itself and passes a property on to
/// them: each value stops at the first repetition.
#[test]
fn a_value_passed_on_to_the_same_component_stops() {
    let mut nodes = vec![layer(
        "SYMBOL",
        30,
        1,
        0,
        "Loop",
        vec![
            ("size", size(100.0, 100.0)),
            definitions(vec![definition(910, "Text", "TEXT", vec![])]),
        ],
    )];
    for local in 31..35 {
        let taken = assignments(&[(910, Set::Outer(910))]);
        let fields = vec![("size", size(10.0, 10.0)), instance_of(30, vec![]), taken];
        nodes.push(layer("INSTANCE", local, 30, local, "Again", fields));
    }
    let mut words = label("x");
    words.push(refs(&[(910, "TEXT_DATA")]));
    nodes.push(layer("TEXT", 36, 30, 36, "Words", words));
    let value = assignments(&[(910, Set::Text("Hi"))]);
    nodes.push(layer(
        "INSTANCE",
        40,
        1,
        9,
        "Use",
        vec![instance_of(30, vec![]), value],
    ));
    let mut nodes = document(nodes);
    crate::component_values::resolve_property_values(&mut nodes);
    let values = nodes
        .last()
        .and_then(|node| node.get_array(crate::component_values::VALUES_KEY));
    // The text of the instance itself, and of no copy inside it.
    assert_eq!(values.map(<[FigValue]>::len), Some(1));
}
