//! Random overrides, values, swaps and nesting: whatever an instance does,
//! the linked import resolves to what the import showed before.

use super::test_support::*;
use super::tests::*;
use crate::kiwi::FigValue;

/// xorshift; the seeds are fixed, so a failure names its document.
struct Random(u64);

impl Random {
    fn next(&mut self, bound: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 33) % u64::from(bound)) as u32
    }

    fn chance(&mut self, percent: u32) -> bool {
        self.next(100) < percent
    }
}

/// Fields one override may set.
fn random_fields(random: &mut Random) -> Fields {
    let mut fields: Fields = Vec::new();
    if random.chance(30) {
        fields.push(("visible", FigValue::Bool(random.chance(50))));
    }
    if random.chance(30) {
        let words = ["Save", "Button", "", "A longer label"];
        fields.push(("textData", characters(words[random.next(4) as usize])));
    }
    if random.chance(20) {
        fields.push(("fillPaints", paint(random.next(3) as f32 / 2.0, 0.5, 0.0)));
    }
    if random.chance(20) {
        fields.push(("size", size(10.0 + random.next(40) as f32, 14.0)));
    }
    if random.chance(10) {
        fields.push(("transform", at(random.next(30) as f32, 3.0)));
    }
    if random.chance(10) {
        fields.push(("opacity", FigValue::Float(random.next(3) as f32 / 2.0)));
    }
    if random.chance(10) {
        fields.push(("name", text("Renamed")));
    }
    if random.chance(10) {
        fields.push(("stackMode", text("VERTICAL")));
    }
    fields
}

fn random_values(random: &mut Random) -> (&'static str, FigValue) {
    let mut values = Vec::new();
    if random.chance(50) {
        let value = [Set::Text("Save"), Set::VarText("Go")];
        values.extend(
            value
                .into_iter()
                .nth(random.next(2) as usize)
                .map(|v| (TEXT_DEF, v)),
        );
    }
    if random.chance(50) {
        let target = [ARROW, PLUS, BUTTON, 777][random.next(4) as usize];
        values.push((ICON_DEF, Set::Swap(target)));
    }
    if random.chance(30) {
        values.push((SHOW_DEF, Set::Bool(random.chance(50))));
    }
    if random.chance(30) {
        values.push((BADGE_DEF, Set::Bool(random.chance(50))));
    }
    for (_, def) in TOGGLED {
        if random.chance(25) {
            values.push((def, Set::Bool(random.chance(50))));
        }
    }
    assignments(&values)
}

/// Overrides for an instance of the button, at `path` inside the owner.
fn random_overrides(random: &mut Random, path: &[u32]) -> Vec<FigValue> {
    let mut out = Vec::new();
    for layer in [LABEL, ICON, BADGE] {
        if random.chance(40) {
            let mut at = path.to_vec();
            at.push(layer);
            let mut fields = random_fields(random);
            if layer == ICON && random.chance(30) {
                fields.push(("overriddenSymbolID", guid(PLUS)));
            }
            out.push(over(&at, fields));
        }
    }
    for layer in SHAPES {
        if random.chance(8) {
            let mut at = path.to_vec();
            at.push(layer);
            out.push(over(&at, random_fields(random)));
        }
    }
    if random.chance(30) {
        let mut at = path.to_vec();
        at.extend([ICON, ARROW + 1]);
        out.push(over(&at, random_fields(random)));
    }
    out
}

/// Layers of [`shapes`] a boolean property drives, with its definition.
const TOGGLED: [(u32, u32); 4] = [(202, 905), (206, 906), (208, 907), (209, 908)];
const SHAPES: [u32; 10] = [200, 201, 202, 203, 204, 205, 206, 207, 208, 209];

fn turned(degrees: f32, x: f32, y: f32) -> FigValue {
    let (sin, cos) = degrees.to_radians().sin_cos();
    obj(vec![
        ("m00", FigValue::Float(cos)),
        ("m01", FigValue::Float(-sin)),
        ("m02", FigValue::Float(x)),
        ("m10", FigValue::Float(sin)),
        ("m11", FigValue::Float(cos)),
        ("m12", FigValue::Float(y)),
    ])
}

/// A turned holder in the button with a mask, a boolean operation, a nested
/// frame and hidden layers in all of them, some far outside.
fn shapes(random: &mut Random) -> Vec<FigValue> {
    let degrees = [0.0, 30.0, 200.0][random.next(3) as usize];
    let place = |random: &mut Random| {
        let far = if random.chance(30) { 90.0 } else { 0.0 };
        turned(
            [0.0, 45.0][random.next(2) as usize],
            random.next(30) as f32 + far,
            random.next(12) as f32 + far,
        )
    };
    let stack = |random: &mut Random| text(["NONE", "HORIZONTAL"][random.next(2) as usize]);
    let mut nodes = Vec::new();
    for (local, parent, kind) in [
        (200, BUTTON, ["GROUP", "FRAME"][random.next(2) as usize]),
        (201, 200, "RECTANGLE"),
        (202, 200, "TEXT"),
        (203, 200, "ELLIPSE"),
        (204, 200, "BOOLEAN_OPERATION"),
        (205, 204, "RECTANGLE"),
        (206, 204, "ELLIPSE"),
        (207, 200, "FRAME"),
        (208, 207, "TEXT"),
        (209, BUTTON, "TEXT"),
    ] {
        let mut fields = match kind {
            "TEXT" => {
                let mut fields = label("Hint");
                fields.retain(|(key, _)| *key != "transform");
                fields
            }
            _ => vec![
                ("size", size(20.0 + random.next(20) as f32, 14.0)),
                ("fillPaints", paint(0.2, local as f32 / 210.0, 0.7)),
            ],
        };
        fields.push(match local {
            200 => ("transform", turned(degrees, 30.0, 6.0)),
            _ => ("transform", place(random)),
        });
        if kind == "FRAME" || kind == "GROUP" {
            fields.push(("frameMaskDisabled", FigValue::Bool(random.chance(50))));
        }
        if local == 207 {
            fields.push(("stackMode", stack(random)));
        }
        if local == 203 {
            fields.push(("mask", FigValue::Bool(random.chance(50))));
        }
        if local == 204 {
            fields.push(("booleanOperation", text("UNION")));
        }
        if local == 209 {
            fields.push(("stackPositioning", text("ABSOLUTE")));
            let side = ["MIN", "CENTER", "MAX", "STRETCH"][random.next(4) as usize];
            fields.push(("horizontalConstraint", text(side)));
        }
        if let Some((_, def)) = TOGGLED.iter().find(|(layer, _)| *layer == local) {
            fields.push(refs(&[(*def, "VISIBLE")]));
            fields.push(("visible", FigValue::Bool(random.chance(40))));
        }
        nodes.push(layer(kind, local, parent, local, "Shape", fields));
    }
    nodes
}

fn random_document(random: &mut Random) -> Vec<FigValue> {
    let mut nodes = kit(["HORIZONTAL", "VERTICAL", "NONE"][random.next(3) as usize]);
    if random.chance(70) {
        nodes.extend(shapes(random));
    }
    let overrides = random_overrides(random, &[]);
    let values = random_values(random);
    nodes.push(layer(
        "SYMBOL",
        70,
        1,
        70,
        "Card",
        vec![
            ("size", size(160.0, 60.0)),
            (
                "stackMode",
                text(["NONE", "VERTICAL"][random.next(2) as usize]),
            ),
        ],
    ));
    nodes.push(layer(
        "INSTANCE",
        71,
        70,
        0,
        "Action",
        vec![
            ("size", size(140.0, 32.0)),
            ("transform", at(10.0, 10.0)),
            instance_of(BUTTON, overrides),
            values,
        ],
    ));
    let mut title = label("Title");
    title.push(refs(&[(950, "TEXT_DATA"), (952, "VISIBLE")]));
    nodes.push(layer("TEXT", 72, 70, 1, "Title", title));
    for local in 100..104 {
        let overrides = random_overrides(random, &[]);
        let values = random_values(random);
        nodes.push(button(local, "Use", overrides, vec![values]));
    }
    for local in 80..84 {
        let mut overrides = random_overrides(random, &[71]);
        if random.chance(60) {
            let mut fields = random_fields(random);
            fields.push(random_values(random));
            overrides.push(over(&[71], fields));
        }
        if random.chance(40) {
            overrides.push(over(&[72], random_fields(random)));
        }
        nodes.push(layer(
            "INSTANCE",
            local,
            1,
            local,
            "Card use",
            vec![
                ("size", size(160.0 + random.next(2) as f32 * 40.0, 60.0)),
                ("transform", at(400.0, 80.0 * (local - 80) as f32)),
                instance_of(70, overrides),
            ],
        ));
    }
    document(nodes)
}

#[test]
fn random_documents_look_the_same() {
    let mut linked = 0;
    for seed in 1..=150u64 {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut nodes = random_document(&mut random);
        if seed % 2 == 0 {
            use_consumption_maps(&mut nodes);
        }
        let document = assert_same_look(&nodes, &format!("seed {seed}"), seed % 3 == 0);
        let json = serde_json::to_string(&document).expect("serializes");
        linked += json.matches("\"type\":\"ref\"").count();
    }
    assert!(linked > 1000, "most instances are linked: {linked}");
}

/// Timing and document size for a file with many instances:
/// `cargo test -p de-figma --lib large_file -- --ignored --nocapture`.
#[test]
#[ignore = "manual timing"]
fn large_file_timing() {
    use super::LinkMode;
    use crate::common::FigLayoutMode;

    let mut random = Random(42);
    let mut nodes = kit("HORIZONTAL");
    for local in 1000..21_000 {
        let overrides = random_overrides(&mut random, &[]);
        let values = random_values(&mut random);
        nodes.push(button(local, "Use", overrides, vec![values]));
    }
    let nodes = document(nodes);
    for round in 0..3 {
        for mode in [LinkMode::Flat, LinkMode::Linked] {
            let started = std::time::Instant::now();
            let import = import(&nodes, FigLayoutMode::Preserve, mode);
            let elapsed = started.elapsed();
            let bytes = serde_json::to_vec(&import.document).expect("serializes");
            eprintln!(
                "round {round} {mode:?}: {elapsed:?}, document {} bytes, {} warnings",
                bytes.len(),
                import.warnings.len()
            );
        }
    }
}

/// Time to build the page of a file with many linked instances, from the
/// document on; run like [`large_file_timing`].
#[test]
#[ignore = "manual timing"]
fn page_scene_timing() {
    use super::LinkMode;
    use crate::common::FigLayoutMode;

    let mut nodes = kit("NONE");
    for local in 1000..6000 {
        let values = assignments(&[(TEXT_DEF, Set::Text("Save"))]);
        nodes.push(button(local, "Use", vec![], vec![values]));
    }
    let nodes = document(nodes);
    for mode in [LinkMode::Flat, LinkMode::Linked] {
        let document = import(&nodes, FigLayoutMode::Preserve, mode).document;
        let mut state = de_editor_core::EditorState::from_opened_document(document);
        state.editor_ui.preserve_authored_geometry = true;
        let best = (0..10)
            .map(|_| {
                let started = std::time::Instant::now();
                let scene = de_pen_loader::editor_state_to_active_page_layout_scene(&state);
                assert!(scene.active_page().is_some());
                started.elapsed()
            })
            .min();
        eprintln!("{mode:?}: {best:?}");
    }
}
