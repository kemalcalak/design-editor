//! A document loaded in parts against the same one loaded in one piece.

use super::super::source_split::split;
use super::super::{fast_load, load_canonical_with_assets};
use super::*;
use jian_ops_schema::image_thumbs::ImageThumbs;
use serde_json::json;

struct Random(u64);

impl Random {
    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % count as u64) as usize
    }
}

fn read(path: &str) -> Option<Vec<u8>> {
    match path {
        "doc.assets/a.png" => Some(vec![1; 5_000]),
        "doc.assets/b.jpg" => Some(vec![2; 40]),
        _ => None,
    }
}

/// Nodes as this and older versions and other tools wrote them.
fn shapes() -> Vec<Value> {
    vec![
        json!({"type": "rectangle", "x": 0.1, "y": 1e-7, "cornerRadius": "$--radius",
               "fill": [{"type": "solid", "color": "#fff"}]}),
        json!({"type": "text", "name": "no content", "padding": [8, "$--radius"]}),
        json!({"type": "text", "content": [{"text": "日本 \"é\"\n"}, {"fontSize": 3}]}),
        json!({"type": "ref", "ref": "n1", "descendants": {"n2": {"type": "text"}}}),
        json!({"type": "image", "src": "doc.assets/a.png"}),
        json!({"type": "image", "src": "./doc.assets/a.png", "fill": "#abcdef"}),
        json!({"type": "image", "src": "op-image:shared"}),
        json!({"type": "image", "src": "op-image:nowhere"}),
        json!({"type": "image"}),
        json!({"type": "rectangle", "fill": [
            {"type": "image", "url": "doc.assets/b.jpg"}, {"type": "image", "url": "op-image:shared"},
            {"type": "shader", "sksl": "uniform shader photo; half4 main(float2 p) { return photo.eval(p); }",
             "uniforms": {"photo": "doc.assets/b.jpg"}}]}),
        json!({"type": "rectangle", "animations": [{"trigger": "mount", "durationMs": 200, "keyframes": [{"offset": 0, "values": {"scale": 0.5}}, {"offset": 1, "values": {"x": 2}}]}]}),
        // Repaired ones, so never read as written.
        json!({"type": "icon", "icon": "star", "library": "lucide"}),
        json!({"type": "path", "geometry": "M0 0L9 9", "stroke": "#112233"}),
        json!({"type": "rectangle", "fill": {"type": "color", "color": "#000", "enabled": false}}),
        json!({"type": "rectangle", "stroke": {"thickness": 2, "fill": "$ink"}}),
        json!({"type": "video", "src": "https://a.b/c.mp4", "poster": "doc.assets/a.png"}),
    ]
}

/// How many of [`shapes`] a document read as written may hold.
const AS_WRITTEN: usize = 11;

/// Shapes the parts give up on: they need the whole document, or fail.
fn odd_shapes() -> Vec<Value> {
    vec![
        json!({"type": "image", "src": "doc.assets/gone.png"}),
        json!({"type": "rectangle", "id": null}),
        json!({"type": "rectangle", "animations": [{"trigger": "mount", "durationMs": 200, "keyframes": [{"offset": 0, "values": {"bogus": 0.5}}, {"offset": 1, "values": {"x": 2}}]}]}),
        json!({"type": "image", "src": format!("data:image/png;base64,{}", "A".repeat(5_000))}),
        json!({"type": "image", "src": "op-image:asset-folder-0"}),
        json!({"type": "nonsense"}),
        json!({"type": "rectangle", "x": "left"}),
        json!(7),
    ]
}

fn node(random: &mut Random, shapes: &[Value], depth: usize, next: &mut usize) -> Value {
    *next += 1;
    let id = format!("n{next}");
    let mut node = if depth > 0 && random.below(2) == 0 {
        let count = random.below(4);
        let children: Vec<Value> = (0..count)
            .map(|_| self::node(random, shapes, depth - 1, next))
            .collect();
        json!({"type": "frame", "layout": "vertical", "children": children})
    } else {
        shapes[random.below(shapes.len())].clone()
    };
    if let Some(node) = node.as_object_mut() {
        node.entry("id").or_insert(json!(id));
    }
    node
}

fn source(seed: u64, odd: bool) -> String {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut shapes = shapes();
    let preserve = random.below(3) == 0;
    if preserve {
        shapes.truncate(AS_WRITTEN);
    }
    let mut next = 0;
    let odd_at = odd.then(|| random.below(3));
    let mut list = |random: &mut Random, place: usize| -> Vec<Value> {
        let count = random.below(9);
        let mut nodes: Vec<Value> = (0..count)
            .map(|_| node(random, &shapes, 3, &mut next))
            .collect();
        if odd_at == Some(place) {
            let odd = odd_shapes();
            let at = random.below(odd.len());
            nodes.push(node(random, &odd[at..=at], 1, &mut next));
        }
        nodes
    };
    let mut root = json!({"version": "1.0.0"});
    root["children"] = json!(list(&mut random, 0));
    root["variables"] = json!({"--radius": {"type": "number", "value": 6}});
    if random.below(4) != 0 {
        root["pages"] = json!((1..3)
            .map(|page| json!({"id": format!("p{page}"), "name": "P",
                               "children": list(&mut random, page), "backgroundColor": "#fff"}))
            .collect::<Vec<_>>());
    }
    let payload = format!("data:image/png;base64,{}", "B".repeat(6_000));
    root["images"] = json!({"shared": payload});
    if random.below(2) == 0 {
        let id = jian_ops_schema::node::image_src::paint_image_id(&payload);
        root["imageThumbs"] = json!({id.to_string(): "/9j/2Q=="});
    }
    match random.below(8) {
        0 => root["version"] = json!("2.8"),
        1 => root["formatVersion"] = json!("1.99"),
        2 => root["formatVersion"] = json!("7.0"),
        3 => root["logicModules"] = json!([]),
        4 => root["somethingNew"] = json!({"children": [1]}),
        5 => {
            root["responsive"] = json!(true);
        }
        _ => {}
    }
    root["editorMeta"] = json!({"activePageIndex": 0, "preserveAuthoredGeometry": preserve});
    if random.below(2) == 0 {
        serde_json::to_string_pretty(&root).expect("json")
    } else {
        root.to_string()
    }
}

/// Every image slot's payload allocation, in order of appearance.
fn payloads(document: &PenDocument) -> Vec<usize> {
    let mut seen: Vec<usize> = Vec::new();
    let pages = document
        .pages
        .iter()
        .flatten()
        .flat_map(|page| &page.children);
    let mut order = std::collections::HashMap::new();
    jian_ops_schema::image_table::visit_legacy_node_roots(
        document.children.iter().chain(pages),
        &mut |source| {
            let next = order.len();
            let at = Arc::as_ptr(&source.as_arc()).cast::<u8>() as usize;
            seen.push(*order.entry(at).or_insert(next));
        },
    );
    seen
}

fn assert_same(got: &CanonicalLoad, want: &CanonicalLoad, label: &str) {
    assert!(got.loaded.value == want.loaded.value, "{label}: document");
    assert_eq!(got.loaded.warnings, want.loaded.warnings, "{label}");
    let (got_report, want_report) = (&got.compatibility, &want.compatibility);
    assert_eq!(
        got_report.normalized_legacy, want_report.normalized_legacy,
        "{label}"
    );
    assert_eq!(
        got_report.patched_legacy_version, want_report.patched_legacy_version,
        "{label}"
    );
    assert_eq!(
        got_report.missing_images, want_report.missing_images,
        "{label}"
    );
    // Whatever shared a payload still does.
    let mut same = std::collections::HashMap::new();
    let slots = payloads(&want.loaded.value);
    for (want, got) in slots.into_iter().zip(payloads(&got.loaded.value)) {
        assert_eq!(*same.entry(want).or_insert(got), got, "{label}: payloads");
    }
    let thumbs = |load: &CanonicalLoad| {
        ImageThumbs::take_for_document(&load.loaded.value).map(|thumbs| format!("{thumbs:?}"))
    };
    assert_eq!(thumbs(got), thumbs(want), "{label}: thumbnails");
}

/// Whether `src` loads in parts, after comparing what it loads as.
fn check(src: &str, label: &str) -> bool {
    let whole = load_canonical_with_assets(src, &read);
    let Some(split) = split(src) else {
        return false;
    };
    let as_written = |split| {
        fast_load::try_load_preserve(src, split).map(|loaded| CanonicalLoad {
            loaded,
            compatibility: CompatibilityReport::default(),
        })
    };
    match (as_written(Some(&split)), as_written(None)) {
        (Some(got), Some(want)) => assert_same(&got, &want, &format!("{label}, as written")),
        (None, None) => {}
        (got, _) => panic!("{label}: as written in parts: {}", got.is_some()),
    }
    let Some(parts) = load(&split, Some(&read)) else {
        return false;
    };
    // Compared with the path it stands in for, not with the one above.
    if !crate::asset_folder::mentions_asset_folder(src) && as_written(None).is_some() {
        return true;
    }
    match whole {
        Ok(whole) => assert_same(&parts, &whole, label),
        Err(error) => panic!("{label}: loads only in parts: {error:?}"),
    }
    true
}

#[test]
fn random_documents_load_as_in_one_piece() {
    let in_parts = |odd: bool| {
        (1..=400)
            .filter(|seed| check(&source(*seed, odd), &format!("seed {seed}, odd {odd}")))
            .count()
    };
    assert!(in_parts(false) > 250);
    // Most of them, unless nothing odd was drawn.
    assert!(in_parts(true) < 200);
}

#[test]
fn templates_load_as_in_one_piece() {
    let templates = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../de-editor-core/assets/scene_templates"
    );
    let mut whole = Vec::new();
    for entry in std::fs::read_dir(templates).expect("templates") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|extension| extension == "de") {
            let src = std::fs::read_to_string(&path).expect("template");
            if !check(&src, &path.display().to_string()) {
                whole.push(src);
            }
        }
    }
    // Two spell a photo out in a node, to be shared with the others.
    assert!(whole.iter().all(|src| src.contains("\"data:image/")));
    assert_eq!(whole.len(), 2);
}

#[test]
fn every_shape_is_one_that_loads() {
    let mut bad = Vec::new();
    for mut shape in shapes() {
        shape["id"] = json!("a");
        let src = json!({"version": "1.0.0", "children": [shape]}).to_string();
        let whole = load_canonical_with_assets(&src, &read);
        let parts = load(&split(&src).expect("splits"), Some(&read));
        if whole.is_err() || parts.is_none() {
            bad.push((src, whole.err().map(|error| error.to_string())));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The public loader takes a large document in parts and a small one, or
/// one the parts give up on, in one piece.
#[test]
fn a_large_document_opens_the_same_either_way() {
    let nodes = |odd: &str| {
        let node = r#"{"type":"frame","id":"n@","children":[{"type":"text","id":"t@"}]}"#;
        let mut nodes: Vec<String> = (0..12_000)
            .map(|n| node.replace('@', &n.to_string()))
            .collect();
        nodes.push(odd.to_owned());
        format!(r#"{{"version":"1.0.0","children":[{}]}}"#, nodes.join(","))
    };
    let good = nodes(r#"{"type":"rectangle","id":"last"}"#);
    assert!(good.len() > PARALLEL_SOURCE_BYTES);
    let loaded = super::super::load_canonical_with_compatibility(&good).expect("loads");
    assert!(loaded.compatibility.normalized_legacy, "content was added");
    assert_eq!(loaded.loaded.value.children.len(), 12_001);

    let repaired = super::super::load_canonical(&nodes(r#"{"type":"rectangle"}"#)).expect("loads");
    let last = de_editor_core::PenNodeExt::id_str(repaired.value.children.last().expect("nodes"));
    assert_eq!(last, "missing-id-1");

    let bad = nodes(r#"{"type":"rectangle","id":"last","x":[}"#);
    let error = match super::super::load_canonical(&bad) {
        Ok(_) => panic!("not JSON"),
        Err(error) => error.to_string(),
    };
    let want = serde_json::from_str::<Value>(&bad)
        .expect_err("not JSON")
        .to_string();
    assert!(
        error.contains(&want),
        "{error}: names the place in the file"
    );
}
