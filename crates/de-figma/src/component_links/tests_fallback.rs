//! What cannot be a property or an instance stays as it was imported before,
//! and the warnings say so.

use super::test_support::*;
use super::tests::*;
use crate::kiwi::FigValue;
use jian_ops_schema::node::PenNode;
use serde_json::json;

fn warned(warnings: &[String], part: &str) -> bool {
    warnings.iter().any(|warning| warning.contains(part))
}

#[test]
fn a_value_the_import_does_not_show_is_reported_and_not_set() {
    let mut nodes = kit("HORIZONTAL");
    nodes.push(button(
        110,
        "Unseen",
        vec![],
        vec![assignments(&[(TEXT_DEF, Set::Text("Save"))])],
    ));
    let import = linked(&document(nodes));
    assert_eq!(props(&import.document, "Unseen"), json!(null));
    assert!(warned(
        &import.warnings,
        "1 instance(s) of \"Button\" set property \"Label\" to \"Save\""
    ));
}

#[test]
fn a_swap_to_a_missing_component_does_not_dangle() {
    let mut nodes = kit("HORIZONTAL");
    nodes.push(button(
        111,
        "Lost",
        vec![],
        vec![assignments(&[(ICON_DEF, Set::Swap(777))])],
    ));
    let import = linked(&document(nodes));
    assert!(warned(
        &import.warnings,
        "a component that was not imported"
    ));
    assert!(matches!(find(&import.document, "Lost"), PenNode::Ref(_)));
}

/// A component on Figma's internal page, where library components live.
#[test]
fn an_instance_of_a_library_component_stays_a_frame() {
    let mut nodes = document(vec![button(
        112,
        "Remote",
        vec![over(&[LABEL], vec![("textData", characters("Save"))])],
        vec![assignments(&[(TEXT_DEF, Set::Text("Save"))])],
    )]);
    nodes.push(layer("CANVAS", 2, 0, 1, "Internal Only Canvas", vec![]));
    for mut node in kit("HORIZONTAL") {
        if node.get("parentIndex").and_then(|p| p.get("guid")) == Some(&guid(1)) {
            let place = obj(vec![("guid", guid(2)), ("position", text("a"))]);
            node.set("parentIndex", place);
        }
        nodes.push(node);
    }
    let import = linked(&nodes);
    let PenNode::Frame(frame) = find(&import.document, "Remote") else {
        panic!("a frame");
    };
    assert_eq!(frame.children.as_ref().map(Vec::len), Some(2));
    assert!(warned(
        &import.warnings,
        "1 instance(s) of \"Button\" with property values imported as frames"
    ));
}

#[test]
fn a_property_without_a_definition_is_named_after_its_layer() {
    let nodes: Vec<FigValue> = kit("HORIZONTAL")
        .into_iter()
        .map(|mut node| {
            if node.get("componentPropDefs").is_some() {
                node.set("componentPropDefs", FigValue::Null);
            }
            node
        })
        .collect();
    let import = linked(&document(nodes));
    let names: Vec<_> = properties(&import.document, "Button").keys().collect();
    assert_eq!(names, ["Badge", "Icon", "Icon 2", "Label"]);
    assert!(warned(&import.warnings, "named after its layer"));
}

/// An override that hides a layer no property drives, and one that shows a
/// hidden layer the master was imported without.
#[test]
fn unbound_visibility_overrides_keep_the_look() {
    let mut nodes = kit("HORIZONTAL");
    nodes.push(layer("TEXT", 25, BUTTON, 5, "Extra", label("Extra")));
    let mut secret = label("Secret");
    secret.push(("visible", FigValue::Bool(false)));
    nodes.push(layer("TEXT", 26, BUTTON, 6, "Secret", secret));
    let hide = vec![over(&[25], vec![("visible", FigValue::Bool(false))])];
    let show = vec![over(&[26], vec![("visible", FigValue::Bool(true))])];
    nodes.push(button(113, "Hides", hide, vec![]));
    nodes.push(button(114, "Shows", show, vec![]));
    let import = linked(&document(nodes));
    let patches = instance(&import.document, "Hides").descendants.as_ref();
    let hidden = patches
        .expect("a patch")
        .values()
        .next()
        .expect("one patch");
    assert_eq!(hidden["visible"], false);
    assert!(matches!(find(&import.document, "Shows"), PenNode::Frame(_)));
    assert!(warned(
        &import.warnings,
        "kept without properties: the layers differ"
    ));
}

#[test]
fn an_image_override_keeps_the_instance_flat() {
    let image = FigValue::Array(vec![obj(vec![
        ("type", text("IMAGE")),
        ("visible", FigValue::Bool(true)),
        (
            "image",
            obj(vec![("hash", FigValue::Bytes(vec![0xab, 0xcd]))]),
        ),
    ])]);
    let mut nodes = kit("HORIZONTAL");
    nodes.push(button(
        115,
        "Photo",
        vec![over(&[LABEL], vec![("fillPaints", image)])],
        vec![],
    ));
    let import = linked(&document(nodes));
    assert!(matches!(find(&import.document, "Photo"), PenNode::Frame(_)));
    assert!(warned(&import.warnings, "an image differs"));
}

#[test]
fn a_component_inside_itself_does_not_recurse() {
    let mut nodes = kit("HORIZONTAL");
    nodes.push(layer(
        "INSTANCE",
        27,
        BUTTON,
        9,
        "Loop",
        vec![("size", size(10.0, 10.0)), instance_of(BUTTON, vec![])],
    ));
    nodes.push(button(116, "Outer", vec![], vec![]));
    let import = import(
        &document(nodes),
        crate::common::FigLayoutMode::DesignEditor,
        super::LinkMode::Linked,
    );
    find(&import.document, "Outer");
}

#[test]
fn malformed_property_records_are_skipped() {
    let junk = || {
        FigValue::Array(vec![
            FigValue::Null,
            text("junk"),
            obj(vec![]),
            obj(vec![("defID", text("x")), ("value", FigValue::Int(3))]),
            obj(vec![("defID", guid(TEXT_DEF))]),
            obj(vec![("id", guid(990)), ("parent", guid(991))]),
            obj(vec![("id", guid(991)), ("parent", guid(990))]),
            FigValue::Array(vec![guid(5)]),
        ])
    };
    let mut nodes = kit("HORIZONTAL");
    nodes.push(button(117, "Junk", vec![], vec![]));
    for node in &mut nodes {
        for key in ["componentPropAssignments", "componentPropsJunk"] {
            node.set(key, junk());
        }
        if node.get("componentPropRefs").is_none() {
            node.set("componentPropRefs", junk());
        }
    }
    let import = linked(&document(nodes));
    assert!(properties(&import.document, "Button").contains_key("Label"));
}

#[test]
fn files_without_properties_import_as_before() {
    let nodes = document(icon(ARROW, "Arrow", 0.0, paint(1.0, 0.0, 0.0)));
    let layout = crate::common::FigLayoutMode::DesignEditor;
    let flat = import(&nodes, layout, super::LinkMode::Flat);
    let with_links = import(&nodes, layout, super::LinkMode::Linked);
    assert_eq!(flat.document, with_links.document);
    assert_eq!(flat.warnings, with_links.warnings);
}
