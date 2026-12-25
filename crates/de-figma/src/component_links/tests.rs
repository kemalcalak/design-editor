//! Component properties and variants a file declares arrive as
//! `componentProperties`, `props` and `componentSet`, and nothing looks
//! different. Every test goes through [`linked`], which checks the look.

use super::test_support::*;
use crate::kiwi::FigValue;
use de_editor_core::PenNodeExt;
use jian_ops_schema::component_props::{BindingField, ComponentPropertyType};
use jian_ops_schema::node::PenNode;
use serde_json::json;

pub(super) const ARROW: u32 = 10;
pub(super) const PLUS: u32 = 12;
pub(super) const BUTTON: u32 = 20;
pub(super) const LABEL: u32 = 21;
pub(super) const ICON: u32 = 22;
pub(super) const BADGE: u32 = 23;
pub(super) const TEXT_DEF: u32 = 901;
pub(super) const ICON_DEF: u32 = 902;
pub(super) const SHOW_DEF: u32 = 903;
pub(super) const BADGE_DEF: u32 = 904;

pub(super) fn icon(component: u32, name: &'static str, x: f32, color: FigValue) -> Vec<FigValue> {
    vec![
        layer(
            "SYMBOL",
            component,
            1,
            component,
            name,
            vec![
                ("size", size(16.0, 16.0)),
                ("transform", at(x, 0.0)),
                ("componentKey", FigValue::Str(format!("key-{name}"))),
            ],
        ),
        layer(
            "RECTANGLE",
            component + 1,
            component,
            0,
            "Glyph",
            vec![
                ("size", size(12.0, 12.0)),
                ("transform", at(2.0, 2.0)),
                ("fillPaints", color),
            ],
        ),
    ]
}

/// Two icons and a button with a text, a swap and two boolean properties;
/// the badge is hidden by default. `stack` is the button's layout.
pub(super) fn kit(stack: &str) -> Vec<FigValue> {
    let mut nodes = icon(ARROW, "Arrow", 0.0, paint(1.0, 0.0, 0.0));
    nodes.extend(icon(PLUS, "Plus", 40.0, paint(0.0, 0.0, 1.0)));
    let mut text_layer = label("Button");
    text_layer.push(refs(&[(TEXT_DEF, "TEXT_DATA")]));
    let mut badge = label("New");
    badge.push(("visible", FigValue::Bool(false)));
    badge.push(refs(&[(BADGE_DEF, "VISIBLE")]));
    let swap = |key| obj(vec![("type", text("COMPONENT")), ("key", text(key))]);
    let preferred = obj(vec![
        ("stringValues", FigValue::Array(vec![text("a"), text("b")])),
        (
            "instanceSwapValues",
            FigValue::Array(vec![
                swap("key-Arrow"),
                swap("key-Plus"),
                swap("key-of-a-library-icon"),
            ]),
        ),
    ]);
    // The loader lines the children of a frame with only a gap up in a row.
    let spacing = if stack == "NONE" { 0.0 } else { 8.0 };
    nodes.extend([
        layer(
            "SYMBOL",
            BUTTON,
            1,
            BUTTON,
            "Button",
            vec![
                ("size", size(140.0, 32.0)),
                ("transform", at(0.0, 40.0)),
                ("stackMode", text(stack)),
                ("stackSpacing", FigValue::Float(spacing)),
                ("fillPaints", paint(0.8, 0.9, 0.8)),
                definitions(vec![
                    definition(TEXT_DEF, "Label#12:3", "TEXT", vec![]),
                    definition(
                        ICON_DEF,
                        "Icon",
                        "INSTANCE_SWAP",
                        vec![("preferredValues", preferred)],
                    ),
                    definition(SHOW_DEF, "Show icon#7:0", "BOOL", vec![]),
                    definition(BADGE_DEF, "Badge", "BOOL", vec![]),
                ]),
            ],
        ),
        layer("TEXT", LABEL, BUTTON, 3, "Label", text_layer),
        layer(
            "INSTANCE",
            ICON,
            BUTTON,
            2,
            "Icon",
            vec![
                ("size", size(16.0, 16.0)),
                ("transform", at(80.0, 8.0)),
                instance_of(ARROW, vec![]),
                refs(&[(ICON_DEF, "OVERRIDDEN_SYMBOL_ID"), (SHOW_DEF, "VISIBLE")]),
            ],
        ),
        layer("TEXT", BADGE, BUTTON, 1, "Badge", badge),
    ]);
    nodes
}

pub(super) fn button(local: u32, name: &str, overrides: Vec<FigValue>, fields: Fields) -> FigValue {
    let mut all = vec![
        ("size", size(140.0, 32.0)),
        ("transform", at(200.0, 40.0 * (local % 50) as f32)),
        instance_of(BUTTON, overrides),
    ];
    all.extend(fields);
    layer("INSTANCE", local, 1, local, name, all)
}

#[test]
fn a_master_declares_its_properties() {
    let mut nodes = kit("NONE");
    nodes.push(button(100, "Plain", vec![], vec![]));
    let import = linked(&document(nodes));
    let declared = properties(&import.document, "Button");

    let names: Vec<_> = declared.keys().map(String::as_str).collect();
    assert_eq!(names, ["Badge", "Icon", "Label", "Show icon"]);
    assert_eq!(declared["Label"].kind, ComponentPropertyType::Text);
    assert_eq!(declared["Label"].default, Some(json!("Button")));
    assert_eq!(declared["Label"].bind[0].field, BindingField::Content);
    assert_eq!(declared["Show icon"].kind, ComponentPropertyType::Boolean);
    assert_eq!(declared["Show icon"].default, Some(json!(true)));
    assert_eq!(declared["Badge"].default, Some(json!(false)));
    let arrow = find(&import.document, "Arrow").id_str();
    let plus = find(&import.document, "Plus").id_str();
    assert_eq!(declared["Icon"].kind, ComponentPropertyType::Instance);
    assert_eq!(declared["Icon"].default, Some(json!(arrow)));
    assert_eq!(declared["Icon"].bind[0].field, BindingField::Ref);
    assert_eq!(
        declared["Icon"].preferred,
        Some(vec![arrow.to_string(), plus.to_string()]),
        "the library icon was not imported"
    );
    assert!(import
        .warnings
        .iter()
        .any(|w| w.starts_with("1 preferred value(s) of property \"Icon\"")));
    assert_eq!(props(&import.document, "Plain"), json!(null));
}

#[test]
fn an_instance_keeps_the_values_it_sets() {
    let mut nodes = kit("NONE");
    nodes.push(button(
        101,
        "Save",
        vec![
            over(&[LABEL], vec![("textData", characters("Save"))]),
            over(&[BADGE], vec![("visible", FigValue::Bool(true))]),
        ],
        vec![assignments(&[
            (TEXT_DEF, Set::Text("Save")),
            (ICON_DEF, Set::Swap(PLUS)),
            (BADGE_DEF, Set::Bool(true)),
        ])],
    ));
    nodes.push(button(
        102,
        "No icon",
        vec![over(&[ICON], vec![("visible", FigValue::Bool(false))])],
        vec![assignments(&[(SHOW_DEF, Set::Bool(false))])],
    ));
    let import = linked(&document(nodes));
    let plus = find(&import.document, "Plus").id_str();
    assert_eq!(
        props(&import.document, "Save"),
        json!({"Label": "Save", "Icon": plus, "Badge": true})
    );
    assert_eq!(
        props(&import.document, "No icon"),
        json!({"Show icon": false}),
        "{:?}",
        instance(&import.document, "No icon")
    );
    assert!(
        !import.warnings.iter().any(|w| w.contains("instance(s)")),
        "{:?}",
        import.warnings
    );
}

#[test]
fn a_value_equal_to_the_default_stays_set() {
    let mut nodes = kit("HORIZONTAL");
    nodes.push(button(
        103,
        "Same",
        vec![],
        vec![assignments(&[
            (TEXT_DEF, Set::Text("Button")),
            (SHOW_DEF, Set::Bool(true)),
        ])],
    ));
    let import = linked(&document(nodes));
    assert_eq!(
        props(&import.document, "Same"),
        json!({"Label": "Button", "Show icon": true})
    );
}

#[test]
fn a_direct_override_of_a_bound_layer_becomes_the_value() {
    let mut nodes = kit("HORIZONTAL");
    nodes.push(button(
        104,
        "Direct",
        vec![over(
            &[LABEL],
            vec![
                ("textData", characters("Direct text")),
                ("fillPaints", paint(1.0, 0.0, 1.0)),
            ],
        )],
        vec![],
    ));
    let import = linked(&document(nodes));
    assert_eq!(
        props(&import.document, "Direct"),
        json!({"Label": "Direct text"})
    );
    let label = find(&import.document, "Label").id_str();
    let reference = instance(&import.document, "Direct");
    let patch = &reference.descendants.as_ref().expect("the colour")[label];
    assert!(patch.get("fill").is_some());
    assert!(patch.get("content").is_none(), "{patch}");
}

#[test]
fn a_value_on_a_hidden_layer_is_kept() {
    let mut nodes = kit("NONE");
    nodes.push(button(
        107,
        "Quiet",
        vec![over(&[BADGE], vec![("textData", characters("Sale"))])],
        vec![],
    ));
    let import = linked(&document(nodes));
    let patches = instance(&import.document, "Quiet").descendants.as_ref();
    let badge = &patches.expect("the badge text")[find(&import.document, "Badge").id_str()];
    assert_eq!(badge, &json!({"content": "Sale"}));
}

#[test]
fn one_property_drives_several_layers() {
    let mut nodes = kit("HORIZONTAL");
    let mut second = label("Button");
    second.push(refs(&[(TEXT_DEF, "TEXT_DATA")]));
    nodes.push(layer("TEXT", 24, BUTTON, 4, "Shadow label", second));
    nodes.push(button(
        105,
        "Both",
        vec![
            over(&[LABEL], vec![("textData", characters("Both"))]),
            over(&[24], vec![("textData", characters("Both"))]),
        ],
        vec![],
    ));
    nodes.push(button(
        106,
        "One",
        vec![over(&[LABEL], vec![("textData", characters("One"))])],
        vec![assignments(&[(TEXT_DEF, Set::Text("One"))])],
    ));
    let import = linked(&document(nodes));
    assert_eq!(
        properties(&import.document, "Button")["Label"].bind.len(),
        2
    );
    assert_eq!(props(&import.document, "Both"), json!({"Label": "Both"}));
    assert!(instance(&import.document, "Both").descendants.is_none());
    // The value reaches the layer without an override too.
    assert_eq!(props(&import.document, "One"), json!({"Label": "One"}));
    assert!(instance(&import.document, "One").descendants.is_none());
}

#[test]
fn duplicate_and_awkward_names_stay_apart() {
    let mut nodes = document(vec![]);
    let mut children = Vec::new();
    let mut defs = Vec::new();
    for (index, name) in ["Text#1:1", "Text#1:2", "Size/Left", "#3:4", "Text 2"]
        .into_iter()
        .enumerate()
    {
        let index = index as u32;
        defs.push(definition(910 + index, name, "TEXT", vec![]));
        let mut fields = label("x");
        fields.push(refs(&[(910 + index, "TEXT_DATA")]));
        children.push(layer("TEXT", 31 + index, 30, index, "Layer", fields));
    }
    nodes.push(layer(
        "SYMBOL",
        30,
        1,
        0,
        "Texts",
        vec![("size", size(100.0, 100.0)), definitions(defs)],
    ));
    nodes.extend(children);
    let import = linked(&nodes);
    let names: Vec<_> = properties(&import.document, "Texts").keys().collect();
    assert_eq!(names, ["Layer", "Size-Left", "Text", "Text 2", "Text 2 2"]);
}

pub(super) fn variants() -> Vec<FigValue> {
    let mut nodes = vec![layer(
        "FRAME",
        40,
        1,
        0,
        "Chip",
        vec![
            ("size", size(200.0, 100.0)),
            ("transform", at(0.0, 0.0)),
            definitions(vec![
                definition(930, "Text", "TEXT", vec![]),
                definition(931, "Size", "VARIANT", vec![]),
                definition(932, "State", "VARIANT", vec![]),
            ]),
            ("isStateGroup", FigValue::Bool(true)),
        ],
    )];
    for (index, (name, y)) in [
        ("Size=Large, State=On", 50.0),
        ("Size=Small, State=On", 0.0),
    ]
    .into_iter()
    .enumerate()
    {
        let local = 41 + 10 * index as u32;
        nodes.push(layer(
            "SYMBOL",
            local,
            40,
            index as u32,
            name,
            vec![
                ("size", size(80.0, 20.0 + 10.0 * index as f32)),
                ("transform", at(0.0, y)),
                ("fillPaints", paint(0.5, index as f32, 0.5)),
                // The variant's own definition stands for the set's.
                definitions(vec![definition(
                    940 + index as u32,
                    "Text",
                    "TEXT",
                    vec![("parentPropDefId", guid(930))],
                )]),
            ],
        ));
        let mut fields = label("Chip");
        fields.push(refs(&[(940 + index as u32, "TEXT_DATA")]));
        nodes.push(layer("TEXT", local + 1, local, 0, "Chip text", fields));
    }
    nodes
}

#[test]
fn a_variant_set_becomes_a_component_set() {
    let mut nodes = variants();
    nodes.push(layer(
        "INSTANCE",
        60,
        1,
        9,
        "Use",
        vec![
            ("size", size(80.0, 20.0)),
            ("transform", at(300.0, 0.0)),
            instance_of(
                41,
                vec![over(&[42], vec![("textData", characters("Hello"))])],
            ),
            assignments(&[(930, Set::Text("Hello"))]),
        ],
    ));
    let import = linked(&document(nodes));
    let PenNode::Frame(set) = find(&import.document, "Chip") else {
        panic!("a frame");
    };
    let set = set.component_set.as_ref().expect("a component set");
    assert_eq!(
        serde_json::to_value(set).unwrap(),
        json!({"axes": {"Size": ["Small", "Large"], "State": ["On"]},
               "default": {"Size": "Small", "State": "On"}}),
        "the top variant is the default"
    );
    for name in ["Size=Large, State=On", "Size=Small, State=On"] {
        let declared = properties(&import.document, name);
        assert_eq!(declared.keys().collect::<Vec<_>>(), ["Text"], "{name}");
    }
    let reference = instance(&import.document, "Use");
    assert_eq!(
        serde_json::to_value(&reference.variant).unwrap(),
        json!({"Size": "Large", "State": "On"})
    );
    assert_eq!(props(&import.document, "Use"), json!({"Text": "Hello"}));
    let state = de_editor_core::EditorState::from_opened_document(import.document);
    assert_eq!(
        de_editor_core::component_set::set_summaries(&state.doc).len(),
        1
    );
}

/// A card holding a button; `defs` and the nested button's fields vary.
pub(super) fn card(defs: Vec<FigValue>, nested: Fields, overrides: Vec<FigValue>) -> Vec<FigValue> {
    let mut nodes = kit("HORIZONTAL");
    let mut fields = vec![
        ("size", size(140.0, 32.0)),
        ("transform", at(10.0, 10.0)),
        instance_of(BUTTON, overrides),
    ];
    fields.extend(nested);
    nodes.push(layer(
        "SYMBOL",
        70,
        1,
        70,
        "Card",
        vec![
            ("size", size(160.0, 60.0)),
            ("transform", at(0.0, 200.0)),
            ("fillPaints", paint(0.9, 0.9, 0.9)),
            definitions(defs),
        ],
    ));
    nodes.push(layer("INSTANCE", 71, 70, 0, "Action", fields));
    let mut title = label("Title");
    title.push(refs(&[(950, "TEXT_DATA")]));
    nodes.push(layer("TEXT", 72, 70, 1, "Title", title));
    nodes
}

pub(super) fn card_instance(name: &str, overrides: Vec<FigValue>, fields: Fields) -> FigValue {
    let mut all = vec![
        ("size", size(160.0, 60.0)),
        ("transform", at(200.0, 200.0)),
        instance_of(70, overrides),
    ];
    all.extend(fields);
    layer("INSTANCE", 80, 1, 80, name, all)
}

#[test]
fn a_nested_instance_keeps_its_own_values() {
    let mut nodes = card(
        vec![definition(950, "Title", "TEXT", vec![])],
        vec![assignments(&[(TEXT_DEF, Set::Text("OK"))])],
        vec![over(&[LABEL], vec![("textData", characters("OK"))])],
    );
    nodes.push(card_instance(
        "Card use",
        vec![
            over(
                &[71],
                vec![assignments(&[
                    (TEXT_DEF, Set::Text("Cancel")),
                    (ICON_DEF, Set::Swap(PLUS)),
                ])],
            ),
            over(&[71, LABEL], vec![("textData", characters("Cancel"))]),
        ],
        vec![],
    ));
    let import = linked(&document(nodes));
    assert_eq!(props(&import.document, "Action"), json!({"Label": "OK"}));
    let action = find(&import.document, "Action").id_str();
    let plus = find(&import.document, "Plus").id_str();
    let patches = instance(&import.document, "Card use").descendants.as_ref();
    assert_eq!(
        patches.expect("nested values")[action]["props"],
        json!({"Label": "Cancel", "Icon": plus})
    );
}

#[test]
fn an_exposed_nested_property_is_set_from_outside() {
    // The nested button takes its label from the card's own definition.
    let mut nodes = card(
        vec![
            definition(950, "Title", "TEXT", vec![]),
            definition(951, "Action label", "TEXT", vec![]),
        ],
        vec![assignments(&[(TEXT_DEF, Set::Outer(951))])],
        vec![],
    );
    nodes.push(card_instance(
        "Card use",
        vec![over(&[71, LABEL], vec![("textData", characters("Go"))])],
        vec![assignments(&[(951, Set::Text("Go"))])],
    ));
    let import = linked(&document(nodes));
    let declared = &properties(&import.document, "Card")["Action label"];
    assert_eq!(declared.kind, ComponentPropertyType::Text);
    assert_eq!(declared.default, Some(json!("Button")));
    assert_eq!(
        declared.bind[0].field,
        BindingField::Prop("Label".to_string())
    );
    assert_eq!(
        props(&import.document, "Card use"),
        json!({"Action label": "Go"})
    );
    assert!(instance(&import.document, "Card use").descendants.is_none());
}
