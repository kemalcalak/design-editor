//! The folder layout written straight from the typed document against the
//! one made by parsing and rewriting the single-file text.

use super::*;
use de_editor_core::SharedDoc;
use jian_ops_schema::PenDocument;
use serde_json::{json, Value};

/// A small deterministic generator, so a failure names its seed.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, count: usize) -> usize {
        (self.next() % count as u64) as usize
    }

    fn one_in(&mut self, count: usize) -> bool {
        self.below(count) == 0
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    fn number(&mut self) -> Value {
        match self.below(6) {
            0 => json!(self.below(2000)),
            1 => json!(self.below(2000) as f64 / 8.0),
            // Every bit of the mantissa in use: read back inexactly.
            2 => json!(f64::from_bits(
                (self.next() >> 12) | (0x3fe0_0000_0000_0000 + ((self.next() % 40) << 52))
            )),
            3 => json!(f64::from_bits(self.next() >> 2) % 1e6),
            4 => json!(-1.0 / (1.0 + self.below(97) as f64)),
            _ => json!(1e13 + self.below(100) as f64),
        }
    }
}

fn large_payload(tag: usize) -> String {
    use base64::Engine as _;
    let bytes: Vec<u8> = (0..4_000).map(|i| (i * 7 + tag) as u8).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:image/png;base64,{encoded}")
}

/// Everything an image slot was ever seen to hold.
fn sources() -> Vec<String> {
    let table_id = format!(
        "{:016x}",
        de_util::fnv::fnv1a64(large_payload(1).as_bytes())
    );
    vec![
        large_payload(1),
        large_payload(1),
        large_payload(2),
        "data:image/png;base64,iVBORw0KGgo=".into(),
        "data:image/JPG;base64,/9j/2Q==".into(),
        "data:image/svg+xml;utf8,<svg a=\"b\">\n</svg>".into(),
        // Large, and not something the folder layout stores.
        format!(
            "data:image/svg+xml;utf8,<svg a=\"b\">{}</svg>",
            "é".repeat(3_000)
        ),
        format!("data:image/png;base64,{}", "*".repeat(5_000)),
        "https://example.com/a.png".into(),
        "doc.assets/0011223344556677.png".into(),
        "other.assets/0011223344556677.png".into(),
        "op-image:missing".into(),
        format!("op-image:{table_id}"),
        String::new(),
    ]
}

const TEXTS: [&str; 8] = [
    "plain",
    "",
    "quote \" slash \\ line\nbreak \u{1} \u{2028}",
    "日本 é 🎨",
    "op-image:missing",
    "data:image/png;base64,iVBORw0KGgo=",
    "doc.assets/x.png",
    "imageThumbs",
];

fn fill(random: &mut Random, sources: &[String], rich: bool) -> Value {
    let kind = if rich { random.below(5) } else { 0 };
    match kind {
        0 | 1 => json!({"type": "solid", "color": "#112233", "opacity": 0.3}),
        2 | 3 => json!({"type": "image", "url": random.pick(sources), "mode": "fill",
                        "opacity": 0.7, "tileScale": 0.1}),
        _ => json!({
            "type": "shader",
            "sksl": "uniform shader photo; uniform float2 size; uniform half4 tint;\nhalf4 main(float2 p) { return photo.eval(p); }",
            "uniforms": {
                "photo": random.pick(sources), "size": [0.1, 2.5], "tint": "data:image/png;base64,AAAA"
            }
        }),
    }
}

fn node(
    random: &mut Random,
    sources: &[String],
    rich: bool,
    depth: usize,
    next: &mut usize,
) -> Value {
    *next += 1;
    let texts = if rich { &TEXTS[..] } else { &TEXTS[..4] };
    let mut node = json!({
        "id": format!("n{next}"), "name": random.pick(texts),
        "x": random.number(), "y": random.number()
    });
    let map = node.as_object_mut().expect("object");
    let mut set = |key: &str, value: Value| {
        map.insert(key.to_owned(), value);
    };
    let children = |random: &mut Random, next: &mut usize| -> Vec<Value> {
        let count = if depth == 0 { 0 } else { random.below(4) };
        (0..count)
            .map(|_| self::node(random, sources, rich, depth - 1, next))
            .collect()
    };
    match random.below(6) {
        0 | 1 => {
            set("type", json!("frame"));
            set("width", random.number());
            set("height", json!("fit_content"));
            set(
                "fill",
                json!([fill(random, sources, rich), fill(random, sources, rich)]),
            );
            set(
                "stroke",
                json!({"thickness": 1.5, "fill": [fill(random, sources, rich)]}),
            );
            set("children", json!(children(random, next)));
        }
        2 => {
            set("type", json!("text"));
            set("content", json!(random.pick(texts)));
            set("fontSize", json!(14));
        }
        3 if rich => {
            set("type", json!("image"));
            set("src", json!(random.pick(sources)));
            set("width", random.number());
        }
        4 => {
            set("type", json!("tabs"));
            set(
                "states",
                json!({"hover": {"fill": [fill(random, sources, rich)],
                                 "stroke": {"thickness": 1, "fill": [fill(random, sources, rich)]}},
                       "pressed": {"fill": []}}),
            );
            // Free-form data that only looks like an image.
            set(
                "state",
                json!({"photo": {"type": "string", "default": random.pick(texts)}}),
            );
            set("children", json!(children(random, next)));
        }
        _ => {
            set("type", json!("rectangle"));
            set("cornerRadius", random.number());
            set("fill", json!([fill(random, sources, rich)]));
        }
    }
    node
}

fn document(seed: u64, rich: bool, roots: usize) -> PenDocument {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let sources = sources();
    let mut next = 0;
    let mut nodes = |random: &mut Random, count: usize| -> Vec<Value> {
        (0..count)
            .map(|_| node(random, &sources, rich, 3, &mut next))
            .collect()
    };
    let children = if random.one_in(3) {
        0
    } else {
        random.below(roots)
    };
    let mut source = json!({
        "version": "1.0.0", "name": random.pick(&TEXTS[..4]),
        "variables": {"gap": {"type": "number", "value": random.number()}},
        "children": nodes(&mut random, children)
    });
    if !random.one_in(4) {
        let pages: Vec<Value> = (0..random.below(4))
            .map(|page| {
                let count = random.below(roots);
                json!({"id": format!("p{page}"), "name": format!("Page {page}"),
                       "children": nodes(&mut random, count), "backgroundColor": "#ffffff"})
            })
            .collect();
        source["pages"] = json!(pages);
    }
    serde_json::from_value(source).expect("document")
}

/// A document wide enough to be saved on several cores.
fn large_document(seed: u64) -> PenDocument {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let sources = sources();
    let mut next = 0;
    let mut nodes = |count: usize| -> Vec<Value> {
        (0..count)
            .map(|_| node(&mut random, &sources, true, 1, &mut next))
            .collect()
    };
    serde_json::from_value(json!({
        "version": "1.0.0", "name": "large",
        "children": nodes(500),
        "pages": [
            {"id": "p0", "name": "Page 0", "children": nodes(700)},
            {"id": "p1", "name": "Page 1", "children": []},
            {"id": "p2", "name": "Page 2", "children": nodes(300)}
        ]
    }))
    .expect("document")
}

/// Thumbnails for some of the document's images, as a load seeds them.
fn thumbnails(random: &mut Random) -> ImageThumbSnapshot {
    let table: serde_json::Map<String, Value> = sources()
        .iter()
        .filter(|_| random.one_in(2))
        .map(|source| (paint_image_id(source).to_string(), json!("/9j/2Q==")))
        .collect();
    let source = json!({"version": "1.0.0", "children": [], "imageThumbs": table}).to_string();
    let loaded = crate::load_canonical(&source).expect("thumbnails load");
    de_editor_core::EditorState::from_opened_document(loaded.value)
        .image_thumbs
        .snapshot()
}

fn as_before(
    document: &PenDocument,
    thumbnails: &ImageThumbSnapshot,
    meta: &Value,
) -> (Vec<u8>, Externalized) {
    let mut text = Vec::new();
    write_document_with_extension(&mut text, document, thumbnails, "editorMeta", meta)
        .expect("single file");
    crate::asset_folder::externalize_source(text, "doc.assets").expect("folder layout")
}

fn assert_same(source: &FolderSource, want: &(Vec<u8>, Externalized), label: &str) {
    let mut text = Vec::new();
    source.write_to(&mut text).expect("memory");
    if text != want.0 {
        let at = text.iter().zip(&want.0).take_while(|(a, b)| a == b).count();
        let near = |text: &[u8]| {
            let range = at.saturating_sub(120)..text.len().min(at + 120);
            String::from_utf8_lossy(&text[range]).into_owned()
        };
        panic!(
            "{label}, byte {at}:\n{}\nwanted\n{}",
            near(&text),
            near(&want.0)
        );
    }
    let sorted = |out: &Externalized| {
        let mut files = out.files.clone();
        files.sort_by(|a, b| a.name.cmp(&b.name));
        files
    };
    assert_eq!(source.externalized.names, want.1.names, "{label}: names");
    assert!(
        sorted(&source.externalized) == sorted(&want.1),
        "{label}: files"
    );
}

#[test]
fn random_documents_are_written_as_the_parsed_rewrite_wrote_them() {
    let (mut changed, mut numbers) = (0, 0);
    for seed in 1..=240 {
        // Some documents name no image at all and stay as serialized.
        let rich = seed % 4 != 0;
        let document = document(seed, rich, if seed % 10 == 0 { 90 } else { 6 });
        let mut random = Random(seed);
        let thumbnails = if seed % 3 == 0 {
            thumbnails(&mut random)
        } else {
            ImageThumbSnapshot::default()
        };
        let meta = json!({"activePageIndex": seed, "zoom": 0.1,
                          "note": if seed % 8 == 0 { "kit.assets/x" } else { "" }});
        let want = as_before(&document, &thumbnails, &meta);
        changed += usize::from(!want.1.names.is_empty());

        let owned = folder_source(&(&document).into(), &thumbnails, &meta, "doc.assets");
        let owned = owned.expect("serializes");
        numbers += owned.parts.iter().filter(|p| !p.splices.is_empty()).count();
        assert_same(&owned, &want, &format!("seed {seed}"));
        let shared = SharedDoc::capture(&document, None);
        let shared = folder_source(&(&shared).into(), &thumbnails, &meta, "doc.assets");
        assert_same(
            &shared.expect("serializes"),
            &want,
            &format!("seed {seed}, shared"),
        );
    }
    assert!(changed > 100, "the documents name files: {changed}");
    assert!(numbers > 100, "and hold something to replace: {numbers}");
}

#[test]
fn a_document_saved_on_several_cores_is_written_the_same() {
    for seed in 1..=3 {
        let document = large_document(seed);
        assert!(DocumentNodes::from(&document).is_large(), "seed {seed}");
        let thumbnails = thumbnails(&mut Random(seed));
        assert!(!thumbnails.is_empty(), "seed {seed}");
        let meta = json!({"activePageIndex": 1});
        let want = as_before(&document, &thumbnails, &meta);
        assert!(!want.1.files.is_empty(), "seed {seed}");
        let got = folder_source(&(&document).into(), &thumbnails, &meta, "doc.assets");
        assert_same(&got.expect("serializes"), &want, &format!("seed {seed}"));
        let shared = SharedDoc::capture(&document, None);
        let shared = DocumentNodes::from(&shared);
        assert!(shared.is_large(), "seed {seed}, shared");
        let got = folder_source(&shared, &thumbnails, &meta, "doc.assets");
        assert_same(
            &got.expect("serializes"),
            &want,
            &format!("seed {seed}, shared"),
        );
    }
}

#[test]
fn a_text_that_would_miss_a_node_is_refused() {
    let document: PenDocument = serde_json::from_value(json!({
        "version": "1.0.0",
        "children": [{"type": "rectangle", "id": "a"}],
        "pages": [{"id": "p", "name": "Page", "children": [
            {"type": "rectangle", "id": "b"}, {"type": "rectangle", "id": "c"}
        ]}]
    }))
    .expect("document");
    let nodes = DocumentNodes::from(&document);
    let joined = |lists: usize, chunks: usize| {
        let mut skeleton = serialize(nodes.skeleton(), Place::Document, 0).expect("skeleton");
        assert_eq!(skeleton.lists.len(), 2);
        let end = skeleton.text.len() - 2;
        skeleton.lists.resize(lists, end);
        let chunks = (0..chunks).map(|_| Part::literal("{}")).collect();
        join(&nodes, &skeleton, chunks, false).map(|_| ())
    };
    assert!(joined(2, 3).is_ok());
    for (lists, chunks) in [(1, 3), (3, 3), (2, 2), (2, 4), (0, 0)] {
        let error = joined(lists, chunks).expect_err("refused").to_string();
        assert!(error.contains("2 node lists and 3 top-level"), "{error}");
    }
}

#[test]
fn a_number_a_parse_reads_inexactly_is_written_as_before() {
    // Which shortest decimals this `serde_json` build reads one step off.
    let mut random = Random(77);
    let inexact: Vec<f64> = std::iter::repeat_with(|| f64::from_bits(random.next() >> 2))
        .filter(|value| {
            let text = value.to_string();
            text.len() < 40 && serde_json::from_str::<f64>(&text).ok() != Some(*value)
        })
        .take(5)
        .collect();
    for value in inexact {
        let document: PenDocument = serde_json::from_value(json!({
            "version": "1.0.0",
            "children": [{"type": "rectangle", "id": "a", "x": value,
                          "name": "data:"}]
        }))
        .expect("document");
        let none = ImageThumbSnapshot::default();
        let want = as_before(&document, &none, &json!({}));
        let got = folder_source(&(&document).into(), &none, &json!({}), "doc.assets");
        assert_same(&got.expect("serializes"), &want, &value.to_string());
    }
}

#[test]
fn a_failed_write_leaves_the_file_and_its_images_alone() {
    let dir = std::env::temp_dir().join(format!("de-folder-save-fail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("doc.de");
    let none = ImageThumbSnapshot::default();
    let save = |document: &PenDocument, fail: bool| {
        save(&path, document, &none, &json!({}), |source| {
            crate::asset_folder::replace_document(&path, |file| {
                source.write_to(file)?;
                if fail {
                    return Err(std::io::Error::other("disk full").into());
                }
                Ok(())
            })
        })
    };
    let before: PenDocument = serde_json::from_value(json!({
        "version": "1.0.0",
        "children": [{"type": "image", "id": "a", "src": large_payload(1)}]
    }))
    .expect("document");
    save(&before, false).expect("first save");
    let listing = || {
        let mut files: Vec<_> = [dir.clone(), dir.join("doc.assets")]
            .iter()
            .flat_map(|dir| std::fs::read_dir(dir).expect("dir"))
            .map(|entry| entry.expect("entry").path())
            .filter(|path| path.is_file())
            .map(|path| (path.clone(), std::fs::read(&path).expect("file")))
            .collect();
        files.sort();
        files
    };
    let kept = listing();
    assert_eq!(kept.len(), 2);

    let after: PenDocument =
        serde_json::from_value(json!({"version": "1.0.0", "children": []})).expect("document");
    save(&after, true).expect_err("the write fails");

    assert_eq!(listing(), kept, "no temp file, no missing image");
    let _ = std::fs::remove_dir_all(dir);
}
