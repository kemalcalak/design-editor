//! Layers a boolean property hides: they must not count for the look, and
//! showing them has to put them where the file shows them.

use super::test_support::*;
use super::tests::*;
use crate::common::FigLayoutMode;
use crate::component_links::LinkMode;
use crate::kiwi::FigValue;
use jian_ops_schema::document::PenDocument;
use jian_ops_schema::node::PenNode;
use serde_json::{json, Value};

const HINT_DEF: u32 = 905;

/// The button in a 30° turned group, with a hidden hint far outside it.
fn turned_group(kind: &str, clip: bool) -> Vec<FigValue> {
    let (sin, cos) = 30f32.to_radians().sin_cos();
    let turned = obj(vec![
        ("m00", FigValue::Float(cos)),
        ("m01", FigValue::Float(-sin)),
        ("m02", FigValue::Float(60.0)),
        ("m10", FigValue::Float(sin)),
        ("m11", FigValue::Float(cos)),
        ("m12", FigValue::Float(20.0)),
    ]);
    let mut hint = label("Hint");
    hint.retain(|(key, _)| *key != "transform");
    hint.push(("transform", at(150.0, 120.0)));
    hint.push(("visible", FigValue::Bool(false)));
    hint.push(refs(&[(HINT_DEF, "VISIBLE")]));
    vec![
        layer(
            "SYMBOL",
            30,
            1,
            0,
            "Turned",
            vec![
                ("size", size(200.0, 100.0)),
                ("fillPaints", paint(0.9, 0.9, 0.9)),
                definitions(vec![definition(HINT_DEF, "Hint", "BOOL", vec![])]),
            ],
        ),
        layer(
            kind,
            31,
            30,
            0,
            "Holder",
            vec![
                ("size", size(80.0, 30.0)),
                ("transform", turned),
                ("frameMaskDisabled", FigValue::Bool(!clip)),
                ("fillPaints", paint(0.2, 0.6, 0.9)),
            ],
        ),
        layer(
            "RECTANGLE",
            32,
            31,
            0,
            "Box",
            vec![
                ("size", size(40.0, 20.0)),
                ("transform", at(4.0, 4.0)),
                ("fillPaints", paint(1.0, 0.0, 0.0)),
            ],
        ),
        layer("TEXT", 33, 31, 1, "Hint", hint),
    ]
}

fn turned_use(value: Option<bool>) -> FigValue {
    let mut fields = vec![
        ("size", size(200.0, 100.0)),
        ("transform", at(300.0, 0.0)),
        instance_of(30, vec![]),
    ];
    if let Some(value) = value {
        fields.push(assignments(&[(HINT_DEF, Set::Bool(value))]));
    }
    layer("INSTANCE", 40, 1, 40, "Use", fields)
}

#[test]
fn a_hidden_layer_does_not_change_what_holds_it() {
    for kind in ["GROUP", "FRAME"] {
        for clip in [true, false] {
            for value in [None, Some(false), Some(true)] {
                let mut nodes = turned_group(kind, clip);
                nodes.push(turned_use(value));
                let import = linked(&document(nodes));
                assert!(properties(&import.document, "Turned").contains_key("Hint"));
                instance(&import.document, "Use");
            }
        }
    }
}

fn set(document: &mut PenDocument, name: &str, property: &str, value: Value) {
    fn walk(nodes: &mut [PenNode], name: &str, property: &str, value: &Value) {
        for node in nodes {
            if let PenNode::Ref(reference) = node {
                if reference.base.name.as_deref() == Some(name) {
                    let props = reference.props.get_or_insert_with(Default::default);
                    props.insert(property.to_string(), value.clone());
                }
            } else if let Some(children) = de_editor_core::PenNodeExt::children_mut(node) {
                walk(children, name, property, value);
            }
        }
    }
    for page in document.pages.iter_mut().flatten() {
        walk(&mut page.children, name, property, &value);
    }
}

/// Setting the property in the editor shows what the file shows with it.
fn assert_switch(layers: impl Fn(bool) -> Vec<FigValue>, property: &str) {
    for layout in [FigLayoutMode::Preserve, FigLayoutMode::DesignEditor] {
        for on in [true, false] {
            let expected = import(&document(layers(on)), layout, LinkMode::Flat);
            let mut switched = import(&document(layers(!on)), layout, LinkMode::Linked);
            instance(&switched.document, "Use");
            set(&mut switched.document, "Use", property, json!(on));
            assert!(
                render(&switched.document, layout) == render(&expected.document, layout),
                "{layout:?}: {property} set to {on} looks different"
            );
        }
    }
}

#[test]
fn a_boolean_shows_and_hides_a_layer_in_place() {
    for (def, property) in [(BADGE_DEF, "Badge"), (SHOW_DEF, "Show icon")] {
        let layers = |on| {
            let mut nodes = kit("NONE");
            let value = assignments(&[(def, Set::Bool(on))]);
            nodes.push(button(100, "Use", vec![], vec![value]));
            nodes
        };
        assert_switch(layers, property);
    }
    let layers = |on| {
        let mut nodes = turned_group("FRAME", true);
        nodes.push(turned_use(Some(on)));
        nodes
    };
    assert_switch(layers, "Hint");
}

/// A layer outside the flow of its auto-layout parent.
#[test]
fn a_boolean_shows_an_absolute_layer_of_an_auto_layout() {
    let layers = |on| {
        let mut nodes = kit("HORIZONTAL");
        for node in &mut nodes {
            if node.get_str("name") == Some("Badge") {
                node.set("stackPositioning", text("ABSOLUTE"));
            }
        }
        let value = assignments(&[(BADGE_DEF, Set::Bool(on))]);
        nodes.push(button(100, "Use", vec![], vec![value]));
        nodes
    };
    assert_switch(layers, "Badge");
}

/// The editor keeps the space of a hidden layer in an auto layout. A switch
/// that shows it again would either leave a gap or cover its siblings.
#[test]
fn a_hidden_layer_in_an_auto_layout_gets_no_switch() {
    for layout in ["HORIZONTAL", "VERTICAL"] {
        let mut nodes = kit(layout);
        let value = |def, on| vec![assignments(&[(def, Set::Bool(on))])];
        nodes.push(button(100, "Plain", vec![], vec![]));
        nodes.push(button(101, "Shown", vec![], value(BADGE_DEF, true)));
        nodes.push(button(102, "Hidden", vec![], value(SHOW_DEF, false)));
        let import = linked(&document(nodes));
        // The badge is hidden in the component: no property.
        let declared = properties(&import.document, "Button");
        assert!(!declared.contains_key("Badge"));
        assert!(declared.contains_key("Show icon"));
        instance(&import.document, "Plain");
        for name in ["Shown", "Hidden"] {
            assert!(matches!(find(&import.document, name), PenNode::Frame(_)));
        }
        for part in [
            "Property \"Badge\" of \"Button\" not connected to 1 layer(s): it is hidden in an auto layout",
            "kept without properties: a property hides a layer of an auto layout",
        ] {
            assert!(
                import.warnings.iter().any(|w| w.contains(part)),
                "{part}: {:?}",
                import.warnings
            );
        }
    }
}
