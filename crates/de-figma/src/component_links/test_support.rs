//! Decoded Figma nodes for the component-link tests, and the check every one
//! of them runs: the linked import resolves to, and renders as, exactly what
//! the import without links gives.
//!
//! No `.fig` file with component properties is in the repository. The records
//! here use the names of Figma's own schema (see `component_schema`); what a
//! real file puts in them is not covered.

use super::LinkMode;
use crate::common::FigLayoutMode;
use crate::kiwi::FigValue;
use crate::node_mapper::{convert_tree_all_pages, resolve_style_references, FigmaImportResult};
use crate::tree::build_tree_owned;
use de_editor_core::{EditorState, PenNodeExt};
use jian_ops_schema::component_props::ComponentProperties;
use jian_ops_schema::document::PenDocument;
use jian_ops_schema::node::{PenNode, RefNode};
use serde_json::Value;

pub(super) type Fields = Vec<(&'static str, FigValue)>;

pub(super) fn obj(fields: Fields) -> FigValue {
    FigValue::Object(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

pub(super) fn text(value: &str) -> FigValue {
    FigValue::Str(value.into())
}

/// Guid `0:<local>`; definitions use locals from 900.
pub(super) fn guid(local: u32) -> FigValue {
    obj(vec![
        ("sessionID", FigValue::Uint(0)),
        ("localID", FigValue::Uint(local)),
    ])
}

pub(super) fn size(x: f32, y: f32) -> FigValue {
    obj(vec![("x", FigValue::Float(x)), ("y", FigValue::Float(y))])
}

pub(super) fn at(x: f32, y: f32) -> FigValue {
    obj(vec![
        ("m00", FigValue::Float(1.0)),
        ("m01", FigValue::Float(0.0)),
        ("m02", FigValue::Float(x)),
        ("m10", FigValue::Float(0.0)),
        ("m11", FigValue::Float(1.0)),
        ("m12", FigValue::Float(y)),
    ])
}

pub(super) fn paint(r: f32, g: f32, b: f32) -> FigValue {
    FigValue::Array(vec![obj(vec![
        ("type", text("SOLID")),
        (
            "color",
            obj(vec![
                ("r", FigValue::Float(r)),
                ("g", FigValue::Float(g)),
                ("b", FigValue::Float(b)),
                ("a", FigValue::Float(1.0)),
            ]),
        ),
        ("visible", FigValue::Bool(true)),
    ])])
}

/// A layer. `order` is its place among its siblings, first = lowest.
pub(super) fn layer(
    kind: &str,
    local: u32,
    parent: u32,
    order: u32,
    name: &str,
    fields: Fields,
) -> FigValue {
    let mut all = vec![
        ("guid", guid(local)),
        ("type", text(kind)),
        ("name", text(name)),
        (
            "parentIndex",
            obj(vec![
                ("guid", guid(parent)),
                ("position", FigValue::Str(format!("{order:04}"))),
            ]),
        ),
    ];
    all.extend(fields);
    obj(all)
}

/// A document with one page (guid 1). A backdrop gives every rendering the
/// same size: the page's bounds count hidden layers, which is the editor's
/// rule for all documents.
pub(super) fn document(layers: Vec<FigValue>) -> Vec<FigValue> {
    let backdrop = vec![
        ("size", size(800.0, 560.0)),
        ("transform", at(-60.0, -60.0)),
        ("fillPaints", paint(1.0, 1.0, 1.0)),
    ];
    let mut nodes = vec![
        obj(vec![("guid", guid(0)), ("type", text("DOCUMENT"))]),
        layer("CANVAS", 1, 0, 0, "Page 1", vec![]),
        layer("RECTANGLE", 3, 1, 0, "Backdrop", backdrop),
    ];
    nodes.extend(layers);
    nodes
}

pub(super) fn characters(value: &str) -> FigValue {
    obj(vec![("characters", text(value))])
}

pub(super) fn label(value: &str) -> Fields {
    vec![
        ("size", size(60.0, 16.0)),
        ("transform", at(12.0, 8.0)),
        ("fontSize", FigValue::Float(12.0)),
        ("textAutoResize", text("WIDTH_AND_HEIGHT")),
        ("fillPaints", paint(0.1, 0.1, 0.1)),
        ("textData", characters(value)),
    ]
}

/// `componentPropRefs`: which definitions drive this layer.
pub(super) fn refs(entries: &[(u32, &str)]) -> (&'static str, FigValue) {
    let entries = entries
        .iter()
        .map(|(def, field)| {
            obj(vec![
                ("defID", guid(*def)),
                ("componentPropNodeField", text(field)),
            ])
        })
        .collect();
    ("componentPropRefs", FigValue::Array(entries))
}

/// Move the bindings to the record newer files keep them in.
pub(super) fn use_consumption_maps(nodes: &mut [FigValue]) {
    for node in nodes {
        let Some(references) = node.get_array("componentPropRefs") else {
            continue;
        };
        let entries = references.iter().filter_map(|reference| {
            let def = reference.get("defID")?.clone();
            let field = reference.get("componentPropNodeField")?.clone();
            let value = obj(vec![("propRefValue", obj(vec![("defId", def)]))]);
            let data = obj(vec![("value", value), ("dataType", text("PROP_REF"))]);
            Some(obj(vec![("variableData", data), ("variableField", field)]))
        });
        let map = obj(vec![("entries", FigValue::Array(entries.collect()))]);
        node.set("componentPropRefs", FigValue::Null);
        node.set("parameterConsumptionMap", map);
    }
}

/// A `ComponentPropDef` of type `kind`.
pub(super) fn definition(def: u32, name: &str, kind: &str, extra: Fields) -> FigValue {
    let mut fields = vec![
        ("id", guid(def)),
        ("name", text(name)),
        ("type", text(kind)),
    ];
    fields.extend(extra);
    obj(fields)
}

pub(super) fn definitions(entries: Vec<FigValue>) -> (&'static str, FigValue) {
    ("componentPropDefs", FigValue::Array(entries))
}

pub(super) enum Set<'a> {
    Text(&'a str),
    /// The text as a variable holds it, a plain string.
    VarText(&'a str),
    /// The value of a property of the surrounding component.
    Outer(u32),
    Bool(bool),
    Swap(u32),
}

/// `componentPropAssignments`: the values an instance sets.
pub(super) fn assignments(entries: &[(u32, Set<'_>)]) -> (&'static str, FigValue) {
    let entries = entries
        .iter()
        .map(|(def, value)| {
            let variable = |value| ("varValue", obj(vec![("value", obj(vec![value]))]));
            let direct = |value| ("value", obj(vec![value]));
            let value = match value {
                Set::Text(value) => direct(("textValue", characters(value))),
                Set::VarText(value) => variable(("textValue", text(value))),
                Set::Outer(def) => variable(("propRefValue", obj(vec![("defId", guid(*def))]))),
                Set::Bool(value) => direct(("boolValue", FigValue::Bool(*value))),
                Set::Swap(component) => direct(("guidValue", guid(*component))),
            };
            obj(vec![("defID", guid(*def)), value])
        })
        .collect();
    ("componentPropAssignments", FigValue::Array(entries))
}

/// An override of the layer at `path` inside an instance.
pub(super) fn over(path: &[u32], fields: Fields) -> FigValue {
    let guids = path.iter().map(|local| guid(*local)).collect();
    let mut all = vec![("guidPath", obj(vec![("guids", FigValue::Array(guids))]))];
    all.extend(fields);
    obj(all)
}

/// `symbolData` of an instance of `component`.
pub(super) fn instance_of(component: u32, overrides: Vec<FigValue>) -> (&'static str, FigValue) {
    (
        "symbolData",
        obj(vec![
            ("symbolID", guid(component)),
            ("symbolOverrides", FigValue::Array(overrides)),
        ]),
    )
}

pub(super) fn import(
    nodes: &[FigValue],
    layout: FigLayoutMode,
    mode: LinkMode,
) -> FigmaImportResult {
    let mut nodes = nodes.to_vec();
    resolve_style_references(&mut nodes);
    let tree = build_tree_owned(nodes).expect("the fixture has a document");
    convert_tree_all_pages(&tree, Vec::new(), "Fixture", layout, mode)
}

/// What a resolved document shows: no ids, no hidden layers, nothing that
/// only describes a component.
fn look(document: &PenDocument) -> Value {
    fn clean(value: &mut Value) {
        match value {
            Value::Array(items) => {
                items.retain(|item| item.get("visible") != Some(&Value::Bool(false)));
                items.iter_mut().for_each(clean);
            }
            Value::Object(map) => {
                for key in [
                    "id",
                    "visible",
                    "reusable",
                    "componentProperties",
                    "componentSet",
                    "variantValues",
                ] {
                    map.remove(key);
                }
                map.values_mut().for_each(clean);
                if map.get("children") == Some(&Value::Array(Vec::new())) {
                    map.remove("children");
                }
            }
            _ => {}
        }
    }
    let resolved = de_editor_core::ref_resolve::resolve_refs_for_canvas(document);
    let mut value = serde_json::to_value(&resolved.pages).expect("pages serialize");
    clean(&mut value);
    value
}

/// The first place two values differ, with both sides.
fn difference(after: &Value, before: &Value, path: &str) -> Option<String> {
    match (after, before) {
        (Value::Object(left), Value::Object(right)) => {
            left.keys().chain(right.keys()).find_map(|key| {
                difference(
                    left.get(key).unwrap_or(&Value::Null),
                    right.get(key).unwrap_or(&Value::Null),
                    &format!("{path}/{key}"),
                )
            })
        }
        (Value::Array(left), Value::Array(right)) if left.len() == right.len() => left
            .iter()
            .zip(right)
            .enumerate()
            .find_map(|(i, (left, right))| difference(left, right, &format!("{path}/{i}"))),
        _ => (after != before).then(|| format!("{path}: {after} instead of {before}")),
    }
}

fn assert_look(after: &PenDocument, before: &PenDocument, what: &str) {
    let (after, before) = (look(after), look(before));
    if after != before {
        let difference = difference(&after, &before, "").unwrap_or_default();
        panic!("{what}: {difference}");
    }
}

pub(super) fn render(document: &PenDocument, layout: FigLayoutMode) -> Vec<u8> {
    let mut state = EditorState::from_opened_document(document.clone());
    state.editor_ui.preserve_authored_geometry = layout == FigLayoutMode::Preserve;
    let scene = de_pen_loader::editor_state_to_active_page_layout_scene(&state);
    let page = scene.active_page().expect("a page");
    de_render_export::render_page_raster_bytes(page, de_render_export::RasterFormat::Png, 1.0)
        .expect("the page renders")
}

/// Every instance names a component of the document, wherever it is written.
fn assert_no_dangling(document: &PenDocument) {
    fn masters(nodes: &[PenNode], out: &mut Vec<String>) {
        for node in nodes {
            if matches!(node, PenNode::Frame(frame) if frame.reusable == Some(true)) {
                out.push(node.id_str().to_string());
            }
            masters(node.children().map_or(&[][..], Vec::as_slice), out);
        }
    }
    fn check(value: &Value, known: &[String]) {
        match value {
            Value::Array(items) => items.iter().for_each(|item| check(item, known)),
            Value::Object(map) => {
                if let Some(Value::String(target)) = map.get("ref") {
                    assert!(known.contains(target), "dangling ref {target}");
                }
                if map.get("type") == Some(&Value::from("instance")) {
                    let ids = map.get("preferred").and_then(Value::as_array);
                    for id in ids.into_iter().flatten().chain(map.get("default")) {
                        let id = id.as_str().unwrap_or_default();
                        assert!(known.iter().any(|known| known == id), "dangling {id}");
                    }
                }
                map.values().for_each(|item| check(item, known));
            }
            _ => {}
        }
    }
    let mut known = Vec::new();
    for page in document.pages.iter().flatten() {
        masters(&page.children, &mut known);
    }
    check(&serde_json::to_value(document).expect("serializes"), &known);
}

/// Import with links in both layout modes and check that nothing looks
/// different. Returns the auto-layout import.
pub(super) fn linked(nodes: &[FigValue]) -> FigmaImportResult {
    for layout in [FigLayoutMode::Preserve, FigLayoutMode::DesignEditor] {
        let before = import(nodes, layout, LinkMode::Flat).document;
        let after = import(nodes, layout, LinkMode::Linked).document;
        assert_look(&after, &before, &format!("{layout:?}"));
        assert!(
            render(&after, layout) == render(&before, layout),
            "{layout:?}: the rendered page changed"
        );
        assert_no_dangling(&after);
    }
    import(nodes, FigLayoutMode::DesignEditor, LinkMode::Linked)
}

/// [`linked`] for tests that build many documents: `what` names this one, and
/// only some are worth the time `pixels` take.
pub(super) fn assert_same_look(nodes: &[FigValue], what: &str, pixels: bool) -> PenDocument {
    let mut last = None;
    for layout in [FigLayoutMode::Preserve, FigLayoutMode::DesignEditor] {
        let before = import(nodes, layout, LinkMode::Flat).document;
        let after = import(nodes, layout, LinkMode::Linked).document;
        assert_look(&after, &before, &format!("{what} {layout:?}"));
        assert!(
            !pixels || render(&after, layout) == render(&before, layout),
            "{what} {layout:?}: the rendered page changed"
        );
        assert_no_dangling(&after);
        last = Some(after);
    }
    last.expect("two layouts")
}

pub(super) fn find<'a>(document: &'a PenDocument, name: &str) -> &'a PenNode {
    fn walk<'a>(nodes: &'a [PenNode], name: &str) -> Option<&'a PenNode> {
        nodes.iter().find_map(|node| {
            if node.base().name.as_deref() == Some(name) {
                return Some(node);
            }
            walk(node.children().map_or(&[][..], Vec::as_slice), name)
        })
    }
    document
        .pages
        .iter()
        .flatten()
        .find_map(|page| walk(&page.children, name))
        .unwrap_or_else(|| panic!("no layer {name}"))
}

pub(super) fn properties<'a>(document: &'a PenDocument, name: &str) -> &'a ComponentProperties {
    match find(document, name) {
        PenNode::Frame(frame) => frame
            .component_properties
            .as_ref()
            .unwrap_or_else(|| panic!("{name} declares no properties")),
        other => panic!("{name} is {other:?}"),
    }
}

pub(super) fn instance<'a>(document: &'a PenDocument, name: &str) -> &'a RefNode {
    match find(document, name) {
        PenNode::Ref(reference) => reference,
        other => panic!("{name} is not an instance: {other:?}"),
    }
}

pub(super) fn props(document: &PenDocument, name: &str) -> Value {
    serde_json::to_value(&instance(document, name).props).expect("props serialize")
}
