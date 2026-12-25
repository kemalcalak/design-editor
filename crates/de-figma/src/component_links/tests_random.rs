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
        values.push((TEXT_DEF, Set::Text("Save")));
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
    if random.chance(30) {
        let mut at = path.to_vec();
        at.extend([ICON, ARROW + 1]);
        out.push(over(&at, random_fields(random)));
    }
    out
}

fn random_document(random: &mut Random) -> Vec<FigValue> {
    let mut nodes = kit(["HORIZONTAL", "VERTICAL", "NONE"][random.next(3) as usize]);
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
        let nodes = random_document(&mut random);
        let document = assert_same_look(&nodes, &format!("seed {seed}"), false);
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
