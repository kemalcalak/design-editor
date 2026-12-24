//! Writing a document in the `.de` folder layout without a JSON tree.
//!
//! [`crate::asset_folder::externalize_source`] turns a serialized document
//! into the folder layout by parsing it, rewriting its image slots and
//! serializing it again: on a ~200k-node file most of a save. Here the typed
//! document is serialized once, one top-level node at a time on several
//! cores, while [`slots::SlotFormatter`] notes where the image slots land.
//! The texts are then written out in order with those slots replaced.
//!
//! The bytes are the ones `externalize_source` produces for the same
//! document (`folder_save_tests.rs` compares them); that function stays for
//! documents held as a JSON tree.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use de_editor_core::document_nodes::DocumentNodes;
use de_editor_core::workers::{on_workers, MAX_WORKERS};
use jian_ops_schema::image_table::{write_document_with_extension, SaveImageOrder};
use jian_ops_schema::image_thumbs::ImageThumbSnapshot;
use jian_ops_schema::node::image_src::paint_image_id;
use jian_ops_schema::node::PenNode;
use serde::Serialize;

use crate::asset_folder::{
    contains, encode_asset, folder_name, folder_path, publish, store, AssetFile, AssetFolderError,
    Externalized, FOLDER_SUFFIX, IMAGE_REF_PREFIX, IMAGE_THUMBS_KEY,
};

mod slots;
use slots::{Place, Scan, Slot, SlotFormatter, Tap};

/// Decoding this many payload bytes is worth starting threads for.
const PARALLEL_PAYLOAD_BYTES: usize = 512 * 1024;

/// A document serialized in the folder layout, ready to be written.
pub struct FolderSource {
    parts: Vec<Part>,
    /// What goes into the asset folder.
    pub externalized: Externalized,
}

/// A run of the document's text and what to write in place of some ranges.
#[derive(Default)]
struct Part {
    text: Vec<u8>,
    /// Ascending and disjoint.
    splices: Vec<(Range<usize>, String)>,
}

impl Part {
    fn literal(text: &str) -> Self {
        Self {
            text: text.as_bytes().to_vec(),
            splices: Vec::new(),
        }
    }
}

impl FolderSource {
    pub fn write_to(&self, writer: &mut impl Write) -> std::io::Result<()> {
        for part in &self.parts {
            let mut at = 0;
            for (range, text) in &part.splices {
                writer.write_all(&part.text[at..range.start])?;
                writer.write_all(text.as_bytes())?;
                at = range.end;
            }
            writer.write_all(&part.text[at..])?;
        }
        Ok(())
    }
}

/// An image payload some slot names, by what identifies it cheaply.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Payload {
    /// A large `data:` URL the serializer replaced by a table reference.
    Shared(SharedPayload),
    /// A `data:` URL written in place.
    Inline(String),
}

#[derive(Clone)]
struct SharedPayload(Arc<str>);

impl PartialEq for SharedPayload {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SharedPayload {}

impl std::hash::Hash for SharedPayload {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (Arc::as_ptr(&self.0) as *const () as usize).hash(state);
    }
}

impl Payload {
    fn text(&self) -> &str {
        match self {
            Payload::Shared(payload) => &payload.0,
            Payload::Inline(payload) => payload,
        }
    }
}

/// What a slot's text says it holds.
enum Source {
    Payload(Payload),
    /// An authored `op-image:` string, which names a payload only if the
    /// document happens to hold one of that id.
    Reference(String),
    /// A file the folder already has.
    File(String),
}

impl Source {
    /// The payload it names, `referenced` being those of the references.
    fn payload<'a>(&'a self, referenced: &'a HashMap<&str, Payload>) -> Option<&'a Payload> {
        match self {
            Source::Payload(payload) => Some(payload),
            Source::Reference(id) => referenced.get(id.as_str()),
            Source::File(_) => None,
        }
    }
}

/// One serialized piece of the document and what was found in it.
#[derive(Default)]
struct Chunk {
    text: Vec<u8>,
    sources: Vec<(Range<usize>, Source)>,
    numbers: Vec<(Range<usize>, String)>,
    /// The text holds one of [`mentions_images`]' needles.
    mentions: bool,
}

/// What one worker's nodes refer to.
#[derive(Default)]
struct Tables {
    /// Table id -> payload.
    images: HashMap<String, Arc<str>>,
    thumbs: BTreeMap<u64, Arc<[u8]>>,
}

/// Serialize `document` with `meta` under `editorMeta`, its images named as
/// files of `folder`.
pub fn folder_source(
    document: &DocumentNodes<'_>,
    thumbnails: &ImageThumbSnapshot,
    meta: &impl Serialize,
    folder: &str,
) -> serde_json::Result<FolderSource> {
    let prefix = format!("{folder}/");
    let (chunks, tables) = serialize_nodes(document, thumbnails, &prefix)?;
    let skeleton = serialize(document.skeleton(), Place::Document, 0)?;
    let meta = serialize(meta, Place::Other, 1)?;

    // Without anything to externalize the text stays exactly as serialized;
    // otherwise it reads as a parsed and re-serialized document.
    let externalize = !tables.images.is_empty()
        || !tables.thumbs.is_empty()
        || chunks.iter().any(|chunk| chunk.mentions)
        || mentions_images(&skeleton.text)
        || mentions_images(&meta.text);

    let mut out = Externalized::default();
    let chunks = if externalize {
        name_images(chunks, &tables.images, &prefix, &mut out)
    } else {
        chunks
            .into_iter()
            .map(|chunk| Part {
                text: chunk.text,
                splices: Vec::new(),
            })
            .collect()
    };

    let mut parts = join(document, &skeleton, chunks, externalize)?;
    parts.push(Part::literal(",\n  \"editorMeta\": "));
    parts.push(cut(&meta, 0..meta.text.len(), externalize));
    if !tables.thumbs.is_empty() {
        parts.push(thumbnail_table(&tables.thumbs, &prefix, &mut out)?);
    }
    parts.push(Part::literal("\n}"));
    Ok(FolderSource {
        parts,
        externalized: out,
    })
}

/// The skeleton's text, still without its closing "\n}", with every node's
/// text back in its list. An error when the lists the skeleton shows are not
/// the document's or a node would be left out: such a text must not be saved.
fn join(
    document: &DocumentNodes<'_>,
    skeleton: &Scan,
    chunks: Vec<Part>,
    externalize: bool,
) -> serde_json::Result<Vec<Part>> {
    let counts = document.lists_in_text_order().map(|list| list.nodes.len());
    let expected = counts.fold((0, 0), |(lists, nodes), count| (lists + 1, nodes + count));
    let found = (skeleton.lists.len(), chunks.len());
    if found != expected {
        return Err(serde::ser::Error::custom(format!(
            "the document has {} node lists and {} top-level nodes, but {} and {} were serialized",
            expected.0, expected.1, found.0, found.1
        )));
    }
    let mut chunks = chunks.into_iter();
    let mut parts = Vec::new();
    let mut at = 0;
    for (list, insert_at) in document.lists_in_text_order().zip(&skeleton.lists) {
        parts.push(cut(skeleton, at..*insert_at, externalize));
        at = *insert_at;
        let indent = if list.is_page { 4 } else { 2 };
        let count = list.nodes.len();
        for (index, chunk) in chunks.by_ref().take(count).enumerate() {
            let lead = if index == 0 { "\n" } else { ",\n" };
            parts.push(Part::literal(&format!("{lead}{:1$}", "", indent * 2)));
            parts.push(chunk);
        }
        if count > 0 {
            parts.push(Part::literal(&format!("\n{:1$}", "", (indent - 1) * 2)));
        }
    }
    parts.push(cut(skeleton, at..skeleton.text.len() - 2, externalize));
    Ok(parts)
}

/// Save `document` at `path` with `meta` under `editorMeta`: its images
/// first, then `commit` publishes the JSON through the host's atomic
/// writer, then the images it no longer names go
/// ([`crate::asset_folder`] owns that order).
pub fn save<'a, D, E>(
    path: &Path,
    document: &'a D,
    thumbnails: &ImageThumbSnapshot,
    meta: &impl Serialize,
    commit: impl FnOnce(&FolderSource) -> Result<(), E>,
) -> Result<(), E>
where
    D: Serialize + SaveImageOrder,
    DocumentNodes<'a>: From<&'a D>,
    E: From<AssetFolderError>,
{
    let (Some(name), Some(folder)) = (folder_name(path), folder_path(path)) else {
        // No folder can be named after this file: everything stays embedded.
        let mut text = Vec::new();
        write_document_with_extension(&mut text, document, thumbnails, "editorMeta", meta)
            .map_err(AssetFolderError::Json)?;
        let splices = Vec::new();
        return commit(&FolderSource {
            parts: vec![Part { text, splices }],
            externalized: Externalized::default(),
        });
    };
    let source =
        folder_source(&document.into(), thumbnails, meta, &name).map_err(AssetFolderError::Json)?;
    publish(&folder, &source.externalized, || commit(&source))
}

/// Every top-level node serialized on its own, in text order.
fn serialize_nodes(
    document: &DocumentNodes<'_>,
    thumbnails: &ImageThumbSnapshot,
    prefix: &str,
) -> serde_json::Result<(Vec<Chunk>, Tables)> {
    let jobs: Vec<(&PenNode, usize)> = document
        .lists_in_text_order()
        .flat_map(|list| {
            let depth = if list.is_page { 4 } else { 2 };
            list.nodes.iter().map(move |node| (*node, depth))
        })
        .collect();
    let workers = if document.is_large() { MAX_WORKERS } else { 1 };
    let next = AtomicUsize::new(0);
    // One image scope per worker, not per node: the scope hashes each
    // payload it meets once.
    let done = on_workers(workers > 1, vec![(); workers], |()| {
        jian_ops_schema::image_table::with_save_scope(thumbnails, |_| {
            let mut tables = Tables::default();
            let mut chunks = Vec::new();
            loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some((node, depth)) = jobs.get(index) else {
                    return Ok::<_, serde_json::Error>((chunks, tables));
                };
                tables.record(node, thumbnails)?;
                chunks.push((index, serialize_node(node, *depth, prefix, &tables)?));
            }
        })
    });
    let mut slots: Vec<Option<Chunk>> = jobs.iter().map(|_| None).collect();
    let mut tables = Tables::default();
    for result in done {
        let (chunks, found) = result?;
        for (index, chunk) in chunks {
            slots[index] = Some(chunk);
        }
        tables.images.extend(found.images);
        tables.thumbs.extend(found.thumbs);
    }
    let chunks = slots
        .into_iter()
        .map(|chunk| chunk.expect("every node was serialized"))
        .collect();
    Ok((chunks, tables))
}

impl Tables {
    /// Note the payloads and thumbnails of `node`'s images. Runs inside the
    /// save scope, which names a large payload `op-image:<id>`.
    fn record(
        &mut self,
        node: &PenNode,
        thumbnails: &ImageThumbSnapshot,
    ) -> serde_json::Result<()> {
        let mut failed = Ok(());
        jian_ops_schema::image_table::visit_legacy_node_roots([node], &mut |source| {
            if source.starts_with(IMAGE_REF_PREFIX) {
                return;
            }
            if !thumbnails.is_empty() {
                let id = paint_image_id(source);
                if let Some(thumb) = thumbnails.get(id) {
                    self.thumbs.entry(id).or_insert_with(|| thumb.clone());
                }
            }
            // Shorter ones are written in place, which `to_string` would
            // show as well.
            if !source.starts_with("data:") {
                return;
            }
            match serde_json::to_string(source) {
                Ok(text) => {
                    let id = text
                        .strip_prefix("\"op-image:")
                        .and_then(|rest| rest.strip_suffix('"'));
                    if let Some(id) = id {
                        if !self.images.contains_key(id) {
                            self.images.insert(id.to_owned(), source.as_arc());
                        }
                    }
                }
                Err(error) => failed = Err(error),
            }
        });
        failed
    }
}

fn serialize_node(
    node: &PenNode,
    depth: usize,
    prefix: &str,
    tables: &Tables,
) -> serde_json::Result<Chunk> {
    let scan = serialize(node, Place::Node, depth)?;
    let mut sources = Vec::new();
    for slot in &scan.slots {
        read_slot(slot, &scan.text, prefix, tables, &mut sources)?;
    }
    sources.sort_by_key(|(range, _)| range.start);
    Ok(Chunk {
        mentions: mentions_images(&scan.text),
        text: scan.text,
        sources,
        numbers: scan.numbers,
    })
}

fn serialize(
    value: &(impl Serialize + ?Sized),
    place: Place,
    depth: usize,
) -> serde_json::Result<Scan> {
    let position = std::cell::Cell::new(0);
    let mut tap = Tap::new(&position);
    let mut scan = Scan::default();
    let formatter = SlotFormatter::new(&position, &mut scan, place, depth);
    value.serialize(&mut serde_json::Serializer::with_formatter(
        &mut tap, formatter,
    ))?;
    scan.text = tap.into_text();
    Ok(scan)
}

/// Resolve the strings of one image or shader fill to what they name.
fn read_slot(
    slot: &Slot,
    text: &[u8],
    prefix: &str,
    tables: &Tables,
    sources: &mut Vec<(Range<usize>, Source)>,
) -> serde_json::Result<()> {
    let string = |range: &Range<usize>| serde_json::from_slice::<String>(&text[range.clone()]);
    match slot {
        Slot::Image(range) => {
            let value = string(range)?;
            let source = if let Some(id) = value.strip_prefix(IMAGE_REF_PREFIX) {
                match tables.images.get(id) {
                    Some(payload) => {
                        Source::Payload(Payload::Shared(SharedPayload(payload.clone())))
                    }
                    None => Source::Reference(id.to_owned()),
                }
            } else {
                match inline_source(value, prefix) {
                    Some(source) => source,
                    None => return Ok(()),
                }
            };
            sources.push((range.clone(), source));
        }
        Slot::Shader { sksl, uniforms } => {
            let sksl = string(sksl)?;
            let children = de_editor_core::shader_images::shader_children(&sksl);
            for (name, value) in uniforms {
                if children.is_empty() || !children.contains(&string(name)?.as_str()) {
                    continue;
                }
                if let Some(source) = inline_source(string(value)?, prefix) {
                    sources.push((value.clone(), source));
                }
            }
        }
    }
    Ok(())
}

fn inline_source(value: String, prefix: &str) -> Option<Source> {
    if value.starts_with("data:") {
        return Some(Source::Payload(Payload::Inline(value)));
    }
    value
        .strip_prefix(prefix)
        .map(|name| Source::File(name.to_owned()))
}

/// Store every payload once and point the slots at their files.
fn name_images(
    chunks: Vec<Chunk>,
    table: &HashMap<String, Arc<str>>,
    prefix: &str,
    out: &mut Externalized,
) -> Vec<Part> {
    let mut payloads: Vec<&Payload> = Vec::new();
    let mut index: HashMap<&Payload, usize> = HashMap::new();
    let referenced: HashMap<&str, Payload> = chunks
        .iter()
        .flat_map(|chunk| &chunk.sources)
        .filter_map(|(_, source)| match source {
            Source::Reference(id) => {
                let payload = table.get(id)?.clone();
                Some((id.as_str(), Payload::Shared(SharedPayload(payload))))
            }
            _ => None,
        })
        .collect();
    for (_, source) in chunks.iter().flat_map(|chunk| &chunk.sources) {
        if let Source::File(name) = source {
            out.names.insert(name.clone());
        }
        if let Some(payload) = source.payload(&referenced) {
            index.entry(payload).or_insert_with(|| {
                payloads.push(payload);
                payloads.len() - 1
            });
        }
    }
    let bytes: usize = payloads.iter().map(|payload| payload.text().len()).sum();
    let paths: Vec<Option<String>> = on_workers(
        bytes >= PARALLEL_PAYLOAD_BYTES,
        payloads.clone(),
        |payload| encode_asset(payload.text()),
    )
    .into_iter()
    .map(|file| file.map(|file| store(file, prefix, out)))
    .collect();

    let splices: Vec<Vec<(Range<usize>, String)>> = chunks
        .iter()
        .map(|chunk| {
            let mut splices = chunk.numbers.clone();
            for (range, source) in &chunk.sources {
                let Some(payload) = source.payload(&referenced) else {
                    continue;
                };
                let text = match (&paths[index[payload]], payload) {
                    (Some(path), _) => json_string(path),
                    // Not an image file: a table entry goes back in place.
                    (None, Payload::Shared(payload)) => json_string(&payload.0),
                    (None, Payload::Inline(_)) => continue,
                };
                splices.push((range.clone(), text));
            }
            splices.sort_by_key(|(range, _)| range.start);
            splices
        })
        .collect();
    drop(index);
    chunks
        .into_iter()
        .zip(splices)
        .map(|(chunk, splices)| Part {
            text: chunk.text,
            splices,
        })
        .collect()
}

/// `range` of the text around the nodes.
fn cut(scan: &Scan, range: Range<usize>, externalize: bool) -> Part {
    let splices = scan
        .numbers
        .iter()
        .filter(|(number, _)| externalize && range.contains(&number.start))
        .map(|(number, text)| {
            let local = number.start - range.start..number.end - range.start;
            (local, text.clone())
        })
        .collect();
    Part {
        text: scan.text[range].to_vec(),
        splices,
    }
}

/// The `imageThumbs` field, its thumbnails stored as files.
fn thumbnail_table(
    thumbs: &BTreeMap<u64, Arc<[u8]>>,
    prefix: &str,
    out: &mut Externalized,
) -> serde_json::Result<Part> {
    let paths: serde_json::Map<String, serde_json::Value> = thumbs
        .iter()
        .map(|(id, bytes)| {
            let file = AssetFile::new(bytes.to_vec(), "jpg");
            (id.to_string(), store(file, prefix, out).into())
        })
        .collect();
    let table = serialize(&paths, Place::Other, 1)?;
    let mut part = Part::literal(&format!(",\n  \"{IMAGE_THUMBS_KEY}\": "));
    part.text.extend(table.text);
    Ok(part)
}

/// Whether a document with this in its text may name images: the probe
/// `externalize_source` decides by.
fn mentions_images(text: &[u8]) -> bool {
    contains(text, b"data:")
        || contains(text, IMAGE_THUMBS_KEY.as_bytes())
        || contains(text, FOLDER_SUFFIX.as_bytes())
}

fn json_string(value: &str) -> String {
    serde_json::Value::from(value).to_string()
}

#[cfg(test)]
#[path = "folder_save_tests.rs"]
mod tests;
