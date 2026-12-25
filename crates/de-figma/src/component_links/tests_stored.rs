//! The records of a file Figma saved, rebuilt by hand in the shape it stores
//! them: bindings only in `parameterConsumptionMap`, values in both `value`
//! and `varValue`, variants with definitions of their own, and preferred
//! components by a key no layer carries.

use super::test_support::*;
use super::tests_values::texts;
use crate::common::FigLayoutMode;
use crate::component_links::LinkMode;
use crate::kiwi::FigValue;
use de_editor_core::PenNodeExt;
use jian_ops_schema::document::PenDocument;
use jian_ops_schema::node::PenNode;
use serde_json::json;

/// The set's `State` axis; Figma numbers such definitions far outside the
/// file's own ids.
const STATE: (u32, u32) = (3_479_705_717, 100_804_006);

fn id((session, local): (u32, u32)) -> FigValue {
    obj(vec![
        ("sessionID", FigValue::Uint(session)),
        ("localID", FigValue::Uint(local)),
    ])
}

fn own(local: u32) -> FigValue {
    id((1, local))
}

fn array(items: Vec<FigValue>) -> FigValue {
    FigValue::Array(items)
}

fn path(guids: &[u32]) -> (&'static str, FigValue) {
    let guids = guids.iter().map(|local| own(*local)).collect();
    ("guidPath", obj(vec![("guids", array(guids))]))
}

fn with(mut fields: Fields, more: Fields) -> Fields {
    fields.extend(more);
    fields
}

/// A layer; `parent` 0 is the page.
fn stored(
    kind: &str,
    local: u32,
    parent: u32,
    position: &str,
    name: &str,
    more: Fields,
) -> FigValue {
    let parent = if parent == 0 { id((0, 1)) } else { own(parent) };
    let mut fields = vec![
        ("guid", own(local)),
        ("phase", text("CREATED")),
        (
            "parentIndex",
            obj(vec![("guid", parent), ("position", text(position))]),
        ),
        ("type", text(kind)),
        ("name", text(name)),
    ];
    if !more.iter().any(|(key, _)| *key == "visible") {
        fields.push(("visible", FigValue::Bool(true)));
    }
    fields.push(("opacity", FigValue::Float(1.0)));
    obj(with(fields, more))
}

fn placed(width: f32, height: f32, x: f32, y: f32) -> Fields {
    vec![("size", size(width, height)), ("transform", at(x, y))]
}

fn text_data(value: &str) -> FigValue {
    let line = obj(vec![
        ("lineType", text("PLAIN")),
        ("styleId", FigValue::Int(0)),
        ("indentationLevel", FigValue::Int(0)),
        ("sourceDirectionality", text("AUTO")),
        ("listStartOffset", FigValue::Int(0)),
        ("isFirstLineOfList", FigValue::Bool(false)),
    ]);
    obj(vec![
        ("characters", text(value)),
        ("lines", array(vec![line])),
    ])
}

/// `varValue` / `variableData`.
fn variable(value: (&'static str, FigValue), kind: &str, resolved: &str) -> FigValue {
    obj(vec![
        ("value", obj(vec![value])),
        ("dataType", text(kind)),
        ("resolvedDataType", text(resolved)),
    ])
}

/// The two ways a value is stored side by side, the first under `direct`.
fn both(direct: &'static str, value: &Set<'_>) -> Fields {
    let (plain, var, kind) = match value {
        Set::Text(value) => (
            ("textValue", text_data(value)),
            ("textDataValue", text_data(value)),
            "TEXT_DATA",
        ),
        Set::Bool(value) => (
            ("boolValue", FigValue::Bool(*value)),
            ("boolValue", FigValue::Bool(*value)),
            "BOOLEAN",
        ),
        Set::Swap(component) => (
            ("guidValue", own(*component)),
            ("symbolIdValue", obj(vec![("guid", own(*component))])),
            "SYMBOL_ID",
        ),
        Set::VarText(_) | Set::Outer(_) => panic!("the file holds no such value"),
    };
    vec![
        (direct, obj(vec![plain])),
        ("varValue", variable(var, kind, kind)),
    ]
}

fn def(local: u32, name: &str, sort: &str, value: Set<'_>, preferred: FigValue) -> FigValue {
    let kind = match value {
        Set::Text(_) => "TEXT",
        Set::Bool(_) => "BOOL",
        _ => "INSTANCE_SWAP",
    };
    let mut fields = vec![("id", own(local)), ("name", text(name))];
    fields.extend(both("initialValue", &value));
    fields.extend([
        ("sortPosition", text(sort)),
        ("type", text(kind)),
        ("preferredValues", preferred),
    ]);
    obj(fields)
}

fn assigned(entries: &[(u32, Set<'_>)]) -> (&'static str, FigValue) {
    let entries = entries
        .iter()
        .map(|(def, value)| obj(with(vec![("defID", own(*def))], both("value", value))));
    ("componentPropAssignments", array(entries.collect()))
}

/// Which definitions drive a layer.
fn driven(entries: &[(u32, &str, &str)]) -> (&'static str, FigValue) {
    let entries = entries.iter().map(|(def, field, resolved)| {
        let reference = ("propRefValue", obj(vec![("defId", own(*def))]));
        obj(vec![
            ("variableData", variable(reference, "PROP_REF", resolved)),
            ("variableField", text(field)),
        ])
    });
    (
        "parameterConsumptionMap",
        obj(vec![("entries", array(entries.collect()))]),
    )
}

/// A 17 px high text driven by `def`.
fn words(value: &str, width: f32, x: f32, y: f32, shade: f32, def: u32) -> Fields {
    with(
        placed(width, 17.0, x, y),
        vec![
            ("fontSize", FigValue::Float(14.0)),
            ("textAutoResize", text("WIDTH_AND_HEIGHT")),
            ("textData", text_data(value)),
            ("fillPaints", paint(shade, shade, shade)),
            driven(&[(def, "TEXT_DATA", "TEXT_DATA")]),
        ],
    )
}

fn stack(spacing: f32, side: f32, top: f32) -> Fields {
    vec![
        ("stackMode", text("HORIZONTAL")),
        ("stackSpacing", FigValue::Float(spacing)),
        ("stackHorizontalPadding", FigValue::Float(side)),
        ("stackVerticalPadding", FigValue::Float(top)),
        ("stackPaddingRight", FigValue::Float(side)),
        ("stackPaddingBottom", FigValue::Float(top)),
        ("stackCounterAlignItems", text("CENTER")),
        (
            "stackCounterSizing",
            text("RESIZE_TO_FIT_WITH_IMPLICIT_SIZE"),
        ),
        ("frameMaskDisabled", FigValue::Bool(true)),
    ]
}

fn button_look() -> Fields {
    let mut fields = stack(8.0, 16.0, 10.0);
    fields.push(("cornerRadius", FigValue::Float(8.0)));
    fields.push(("fillPaints", paint(0.15, 0.35, 0.9)));
    fields
}

fn card_look() -> Fields {
    vec![
        ("cornerRadius", FigValue::Float(12.0)),
        ("fillPaints", paint(0.95, 0.95, 0.97)),
        ("frameMaskDisabled", FigValue::Bool(true)),
    ]
}

fn chip_look(color: FigValue) -> Fields {
    let mut fields = stack(0.0, 12.0, 6.0);
    fields.push(("cornerRadius", FigValue::Float(14.0)));
    fields.push(("fillPaints", color));
    fields
}

fn grey() -> FigValue {
    paint(0.85, 0.85, 0.88)
}

fn sky() -> FigValue {
    paint(0.6, 0.85, 1.0)
}

/// What Figma computed for a layer of an instance; empty when nothing moved.
fn derived(guids: &[u32], fields: Fields) -> FigValue {
    obj(with(vec![path(guids)], fields))
}

/// The derived record of a text; Figma leaves the text itself out.
fn derived_text(guids: &[u32], width: f32, moved: Option<FigValue>) -> FigValue {
    let layout = obj(vec![("layoutSize", size(width, 17.0))]);
    let mut fields = vec![("derivedTextData", layout), ("size", size(width, 17.0))];
    fields.extend(moved.map(|place| ("transform", place)));
    derived(guids, fields)
}

fn use_of(component: u32, name: &str, extra: Vec<FigValue>, derived: Vec<FigValue>) -> Fields {
    let mut overrides = vec![obj(vec![("name", text(name)), path(&[component])])];
    overrides.extend(extra);
    let data = obj(vec![
        ("symbolID", own(component)),
        ("symbolOverrides", array(overrides)),
        ("uniformScaleFactor", FigValue::Float(1.0)),
    ]);
    vec![("symbolData", data), ("derivedSymbolData", array(derived))]
}

fn icons() -> Vec<FigValue> {
    let glyph = |fields| with(placed(14.0, 14.0, 1.0, 1.0), fields);
    let star = glyph(vec![
        ("fillPaints", paint(1.0, 0.8, 0.0)),
        ("count", FigValue::Uint(5)),
        ("starInnerScale", FigValue::Float(0.381_966)),
    ]);
    let dot = glyph(vec![("fillPaints", paint(1.0, 0.2, 0.3))]);
    let icon = |x| placed(16.0, 16.0, x, 0.0);
    vec![
        stored("SYMBOL", 2, 0, "!", "Icon/Star", icon(0.0)),
        stored("STAR", 3, 2, "!", "Star", star),
        stored("SYMBOL", 4, 0, "\"", "Icon/Dot", icon(40.0)),
        stored("ELLIPSE", 5, 4, "!", "Ellipse", dot),
    ]
}

fn button_and_card() -> Vec<FigValue> {
    let none = || obj(vec![]);
    let key = |key| obj(vec![("type", text("COMPONENT")), ("key", text(key))]);
    let keys = array(vec![
        key("3f0e1127e5e11ea30e98a98ada1ff48257ca53a6"),
        key("1dd667c7ff3275195b4afbabe55ed11834fcc5f6"),
    ]);
    let button = array(vec![
        def(0, "Label", "\"", Set::Text("Button"), none()),
        def(1, "Show icon", "#", Set::Bool(true), none()),
        def(
            2,
            "Icon",
            "$",
            Set::Swap(2),
            obj(vec![("instanceSwapValues", keys)]),
        ),
    ]);
    let card = array(vec![
        def(3, "Title", "\"", Set::Text("Title"), none()),
        def(4, "Show badge", "#", Set::Bool(false), none()),
    ]);
    let defs = |defs| vec![("componentPropDefs", defs)];
    let icon = with(
        with(
            placed(16.0, 16.0, 16.0, 10.5),
            use_of(2, "Icon", vec![], vec![derived(&[3], vec![])]),
        ),
        vec![driven(&[
            (1, "VISIBLE", "BOOLEAN"),
            (2, "OVERRIDDEN_SYMBOL_ID", "SYMBOL_ID"),
        ])],
    );
    let badge = with(
        placed(40.0, 16.0, 164.0, 16.0),
        vec![
            ("visible", FigValue::Bool(false)),
            ("cornerRadius", FigValue::Float(8.0)),
            ("fillPaints", paint(0.1, 0.7, 0.3)),
            driven(&[(4, "VISIBLE", "BOOLEAN")]),
        ],
    );
    let action = with(
        with(placed(100.0, 37.0, 16.0, 84.0), button_look()),
        use_of(6, "Action", vec![], vec![derived(&[7, 3], vec![])]),
    );
    let button = with(
        with(placed(100.0, 37.0, 0.0, 60.0), button_look()),
        defs(button),
    );
    let card = with(
        with(placed(220.0, 140.0, 0.0, 160.0), card_look()),
        defs(card),
    );
    let label = words("Button", 44.0, 40.0, 10.0, 1.0, 0);
    let title = words("Title", 30.0, 16.0, 16.0, 0.1, 3);
    vec![
        stored("SYMBOL", 6, 0, "#", "Button", button),
        stored("INSTANCE", 7, 6, "!", "Icon", icon),
        stored("TEXT", 9, 6, "\"", "Label", label),
        stored("SYMBOL", 10, 0, "$", "Card", card),
        stored("TEXT", 11, 10, "!", "Title", title),
        stored("ROUNDED_RECTANGLE", 12, 10, "\"", "Badge", badge),
        stored("INSTANCE", 13, 10, "#", "Action", action),
    ]
}

fn chip_set() -> Vec<FigValue> {
    let none = || obj(vec![]);
    let axis = obj(vec![
        ("id", id(STATE)),
        ("name", text("State")),
        ("initialValue", none()),
        ("sortPosition", text("\"")),
        ("type", text("VARIANT")),
        ("preferredValues", none()),
        (
            "varValue",
            variable(("textValue", text("")), "STRING", "STRING"),
        ),
    ]);
    let order = obj(vec![
        ("property", text("State")),
        ("values", array(vec![text("Default"), text("Active")])),
    ]);
    let defs = array(vec![def(5, "Text", "\"", Set::Text("Chip"), none()), axis]);
    let set = with(
        placed(145.0, 29.0, 0.0, 340.0),
        vec![
            ("isStateGroup", FigValue::Bool(true)),
            ("stateGroupPropertyValueOrders", array(vec![order])),
            ("componentPropDefs", defs),
        ],
    );
    let variant = |def: u32, value, x, color| {
        let own_def = obj(vec![("id", own(def)), ("parentPropDefId", own(5))]);
        let spec = obj(vec![("propDefId", id(STATE)), ("value", text(value))]);
        with(
            with(placed(55.0, 29.0, x, 0.0), chip_look(color)),
            vec![
                ("componentPropDefs", array(vec![own_def])),
                ("variantPropSpecs", array(vec![spec])),
            ],
        )
    };
    let chip = |def| words("Chip", 31.0, 12.0, 6.0, 0.1, def);
    let default = variant(6, "Default", 0.0, grey());
    let active = variant(7, "Active", 90.0, sky());
    vec![
        stored("SYMBOL", 17, 21, "!", "State=Default", default),
        stored("TEXT", 18, 17, "!", "Text", chip(6)),
        stored("SYMBOL", 19, 21, "\"", "State=Active", active),
        stored("TEXT", 20, 19, "!", "Text", chip(7)),
        stored("FRAME", 21, 0, "'", "Chip", set),
    ]
}

/// Overrides, computed layers and the instance's own property values.
type Changes = (Vec<FigValue>, Vec<FigValue>, Fields);

fn button_use(
    local: u32,
    position: &str,
    name: &str,
    width: f32,
    x: f32,
    how: Changes,
) -> FigValue {
    let look = with(placed(width, 37.0, x, 60.0), button_look());
    let fields = with(with(look, use_of(6, name, how.0, how.1)), how.2);
    stored("INSTANCE", local, 0, position, name, fields)
}

fn card_use(local: u32, position: &str, name: &str, x: f32, how: Changes) -> FigValue {
    let look = with(placed(220.0, 140.0, x, 160.0), card_look());
    let fields = with(with(look, use_of(10, name, how.0, how.1)), how.2);
    stored("INSTANCE", local, 0, position, name, fields)
}

fn instances() -> Vec<FigValue> {
    let star = || derived(&[7, 3], vec![]);
    let start = || Some(at(16.0, 10.0));
    let renamed_icon = obj(vec![
        ("name", text("Icon")),
        path(&[7]),
        ("overrideLevel", FigValue::Uint(1)),
    ]);
    let nested_button = obj(vec![
        assigned(&[(0, Set::Text("Buy now")), (1, Set::Bool(false))]),
        path(&[13]),
    ]);
    let default_chip = with(
        with(placed(55.0, 29.0, 320.0, 350.0), chip_look(grey())),
        use_of(17, "chip default", vec![], vec![]),
    );
    let active_chip = with(
        with(placed(83.0, 29.0, 420.0, 350.0), chip_look(sky())),
        with(
            use_of(
                19,
                "chip active",
                vec![],
                vec![derived_text(&[20], 59.0, None)],
            ),
            vec![assigned(&[(7, Set::Text("Selected"))])],
        ),
    );
    vec![
        button_use(
            22,
            "(",
            "button default",
            100.0,
            320.0,
            (vec![], vec![star()], vec![]),
        ),
        button_use(
            26,
            ")",
            "button save no icon",
            65.0,
            460.0,
            (
                vec![],
                vec![star(), derived_text(&[9], 33.0, start())],
                vec![assigned(&[(0, Set::Text("Save")), (1, Set::Bool(false))])],
            ),
        ),
        button_use(
            30,
            "*",
            "button swapped",
            99.0,
            600.0,
            (
                vec![renamed_icon],
                vec![derived(&[7, 5], vec![]), derived_text(&[9], 43.0, None)],
                vec![assigned(&[(0, Set::Text("Delete")), (2, Set::Swap(4))])],
            ),
        ),
        button_use(
            35,
            "+",
            "button direct text",
            96.0,
            740.0,
            (
                vec![],
                vec![star(), derived_text(&[9], 40.0, None)],
                vec![assigned(&[(0, Set::Text("Direct"))])],
            ),
        ),
        card_use(
            39,
            ",",
            "card default",
            320.0,
            (
                vec![],
                vec![
                    derived(&[12], vec![]),
                    derived(&[13], vec![]),
                    derived(&[13, 7, 3], vec![]),
                ],
                vec![],
            ),
        ),
        card_use(
            46,
            "-",
            "card badge nested",
            560.0,
            (
                vec![nested_button],
                vec![
                    derived_text(&[11], 55.0, None),
                    derived(&[12], vec![]),
                    derived(&[13], vec![("size", size(89.0, 37.0))]),
                    derived(&[13, 7, 3], vec![]),
                    derived_text(&[13, 9], 57.0, start()),
                ],
                vec![assigned(&[
                    (3, Set::Text("Pro plan")),
                    (4, Set::Bool(true)),
                ])],
            ),
        ),
        stored("INSTANCE", 53, 0, ".", "chip default", default_chip),
        stored("INSTANCE", 55, 0, "/", "chip active", active_chip),
    ]
}

fn file() -> Vec<FigValue> {
    document([icons(), button_and_card(), chip_set(), instances()].concat())
}

/// The names of the layers an instance shows, sorted.
fn layers(document: &PenDocument, name: &str) -> Vec<String> {
    fn walk(node: &PenNode, out: &mut Vec<String>) {
        for child in node.children().into_iter().flatten() {
            out.push(child.base().name.clone().unwrap_or_default());
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(find(document, name), &mut out);
    out.sort();
    out
}

#[test]
fn every_instance_shows_what_figma_shows() {
    let nodes = file();
    let flat = import(&nodes, FigLayoutMode::Preserve, LinkMode::Flat).document;
    for (name, words, names) in [
        ("button default", "Button", "Icon Label Star"),
        ("button save no icon", "Save", "Label"),
        ("button swapped", "Delete", "Ellipse Icon Label"),
        ("button direct text", "Direct", "Icon Label Star"),
        (
            "card default",
            "Button, Title",
            "Action Icon Label Star Title",
        ),
        (
            "card badge nested",
            "Buy now, Pro plan",
            "Action Badge Label Title",
        ),
        ("chip default", "Chip", "Text"),
        ("chip active", "Selected", "Text"),
    ] {
        assert_eq!(texts(&nodes, name).join(", "), words, "{name}");
        assert_eq!(layers(&flat, name).join(" "), names, "{name}");
    }
}

#[test]
fn every_instance_is_linked_with_its_values() {
    let import = linked(&file());
    let doc = &import.document;
    let dot = find(doc, "Icon/Dot").id_str();
    for (name, component, values) in [
        ("button default", "Button", json!(null)),
        (
            "button swapped",
            "Button",
            json!({"Icon": dot, "Label": "Delete"}),
        ),
        ("button direct text", "Button", json!({"Label": "Direct"})),
        ("card default", "Card", json!(null)),
        (
            "card badge nested",
            "Card",
            json!({"Title": "Pro plan", "Show badge": true}),
        ),
        ("chip default", "State=Default", json!(null)),
        ("chip active", "State=Active", json!({"Text": "Selected"})),
    ] {
        assert_eq!(instance(doc, name).target, find(doc, component).id_str());
        assert_eq!(props(doc, name), values, "{name}");
    }
    for (name, state) in [("chip default", "Default"), ("chip active", "Active")] {
        let variant = serde_json::to_value(&instance(doc, name).variant).expect("serializes");
        assert_eq!(variant, json!({ "State": state }), "{name}");
    }
    // The icon is hidden in the flow of an auto layout: a frame.
    let flat = find(doc, "button save no icon");
    assert!(matches!(flat, PenNode::Frame(_)), "{flat:?}");
    let nested = instance(doc, "card badge nested").descendants.as_ref();
    let nested = &nested.expect("the nested button")[find(doc, "Action").id_str()];
    assert_eq!(nested["type"], "frame");

    let mut warnings = import.warnings.clone();
    warnings.sort();
    assert_eq!(
        warnings,
        [
            "2 instance(s) of \"Button\" kept without properties: a property hides a layer of an \
             auto layout, where the editor keeps its space",
            "2 preferred value(s) of property \"Icon\" of \"Button\" left out: no component in \
             the file carries their keys",
        ]
    );
}

/// Older files mark a set only by the axes it declares.
#[test]
fn a_frame_that_declares_an_axis_is_a_set() {
    let mut nodes = file();
    for node in &mut nodes {
        if let FigValue::Object(fields) = node {
            fields.retain(|(key, _)| {
                !matches!(
                    key.as_ref(),
                    "isStateGroup" | "stateGroupPropertyValueOrders"
                )
            });
        }
    }
    let import = linked(&nodes);
    let PenNode::Frame(set) = find(&import.document, "Chip") else {
        panic!("a frame");
    };
    let set = serde_json::to_value(&set.component_set).expect("serializes");
    assert_eq!(set["axes"], json!({"State": ["Default", "Active"]}));
    assert!(instance(&import.document, "chip active").variant.is_some());
}

/// A reference without a field drives what the definition's type says.
#[test]
fn a_reference_without_a_field_goes_by_the_type() {
    let mut nodes = file();
    for node in &mut nodes {
        let Some(map) = node.get("parameterConsumptionMap").cloned() else {
            continue;
        };
        let entries = map.get_array("entries").unwrap_or_default().iter();
        let refs = entries.map(|entry| {
            let value = entry.get("variableData").and_then(|data| data.get("value"));
            let def = value.and_then(|value| value.get("propRefValue")?.get("defId"));
            obj(vec![("defID", def.expect("a definition").clone())])
        });
        let refs = array(refs.collect());
        node.set("componentPropRefs", refs);
        node.set("parameterConsumptionMap", FigValue::Null);
    }
    let import = linked(&nodes);
    let dot = find(&import.document, "Icon/Dot").id_str();
    assert_eq!(
        props(&import.document, "button swapped"),
        json!({"Icon": dot, "Label": "Delete"})
    );
    assert_eq!(
        props(&import.document, "card badge nested"),
        json!({"Title": "Pro plan", "Show badge": true})
    );
}
