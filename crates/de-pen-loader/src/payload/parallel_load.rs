//! Loading a large document with its top-level nodes parsed on several
//! cores.
//!
//! [`source_split`](super::source_split) takes the nodes out of the source.
//! Workers take them through the steps the whole document goes through in
//! [`super::load_canonical_on_stack`] (parse, read the folder's images,
//! repair legacy shapes, convert), and what is left of the document goes
//! through the schema's own loader. Every step works on one node at a time
//! except those listed in [`needs_whole_document`]. Anything a worker cannot
//! decide on its own, every error included, gives `None`: the caller then
//! loads the document in one piece, so results, warnings and messages are
//! the ones of that path (`parallel_load_tests.rs` compares them).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use de_editor_core::workers::{on_workers, MAX_WORKERS};
use jian_ops_schema::node::image_src::intern::with_load_scope;
use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;
use serde_json::Value;

use super::source_split::{ListOwner, SplitSource};
use super::{legacy_normalize, missing_ids, CanonicalLoad, CompatibilityReport};
use crate::asset_folder::{self, FILE_ID_PREFIX, IMAGES_KEY};
use crate::pen_dev::AssetReader;

/// A shorter source is parsed as fast on one thread.
pub(super) const PARALLEL_SOURCE_BYTES: usize = 512 * 1024;

/// Enough batches that one with heavy boards does not hold up the rest.
const BATCHES: usize = MAX_WORKERS * 4;

/// Payloads this long are shared between the nodes of one load
/// (`image_src::intern`), which batches on their own could not do.
const INTERNED_LEN: usize = 4096;

/// The `images` table of a document: id to payload.
pub(super) type ImageTable = HashMap<String, Arc<str>>;

impl SplitSource<'_> {
    /// The nodes of every list converted by `convert`, one batch of them at
    /// a time.
    fn convert(
        &self,
        convert: impl Fn(&[&str]) -> Option<Vec<PenNode>> + Sync,
    ) -> Option<Vec<PenNode>> {
        let nodes: Vec<&str> = self
            .lists
            .iter()
            .flat_map(|(_, nodes)| nodes)
            .copied()
            .collect();
        let batch_bytes = nodes.iter().map(|node| node.len()).sum::<usize>() / BATCHES;
        let mut batches: Vec<&[&str]> = Vec::with_capacity(BATCHES + 1);
        let (mut start, mut bytes) = (0, 0);
        for (index, node) in nodes.iter().enumerate() {
            bytes += node.len();
            if bytes > batch_bytes {
                batches.push(&nodes[start..=index]);
                (start, bytes) = (index + 1, 0);
            }
        }
        batches.push(&nodes[start..]);
        // Before any work on them: a document read whole after all is slower.
        let checked = on_workers(true, batches.clone(), |batch| {
            !batch.iter().any(|node| needs_whole_table(node))
        });
        if checked.contains(&false) {
            return None;
        }
        let mut all = Vec::with_capacity(nodes.len());
        for batch in on_workers(true, batches, convert) {
            all.extend(batch?);
        }
        Some(all)
    }

    /// Put `nodes` into the lists of `document`, loaded from the skeleton.
    fn fill(&self, document: &mut PenDocument, nodes: Vec<PenNode>) -> Option<()> {
        let mut nodes = nodes.into_iter();
        for (owner, texts) in &self.lists {
            let list = match owner {
                ListOwner::Document => &mut document.children,
                ListOwner::Page(index) => &mut document.pages.as_mut()?.get_mut(*index)?.children,
            };
            *list = nodes.by_ref().take(texts.len()).collect();
        }
        Some(())
    }

    /// Fill the lists of `document` with the nodes as they are written, for
    /// [`super::fast_load`].
    pub(super) fn fill_as_written(
        &self,
        document: &mut PenDocument,
        images: &ImageTable,
    ) -> Option<()> {
        let nodes = self.convert(|batch| {
            with_load_scope(images.clone(), || {
                let nodes = batch.iter().map(|node| super::deserialize_deep(node));
                nodes.collect::<Result<_, _>>().ok()
            })
        })?;
        self.fill(document, nodes)
    }
}

/// Whether an image of `node` depends on the images of other batches: a
/// payload spelled out here that the loader would share, or a reference that
/// could mean a file ([`asset_folder::reference_files`]).
fn needs_whole_table(node: &str) -> bool {
    let has_file_id = memchr::memmem::find(node.as_bytes(), FILE_ID_PREFIX.as_bytes()).is_some();
    has_file_id
        || memchr::memmem::find_iter(node.as_bytes(), b"\"data:").any(|at| {
            crate::editor_meta::string_end(node.as_bytes(), at)
                .is_none_or(|end| end - at > INTERNED_LEN)
        })
}

/// The document `split` was taken from, as the DOM path loads it.
pub(super) fn load(
    split: &SplitSource<'_>,
    assets: Option<AssetReader<'_>>,
) -> Option<CanonicalLoad> {
    let mut root: Value = serde_json::from_str(&split.skeleton).ok()?;
    if needs_whole_document(&root) {
        return None;
    }
    if let Some(assets) = assets {
        if !asset_folder::resolve(&mut root, assets).is_empty() {
            return None;
        }
    }
    let (mut normalized_legacy, numbers) = legacy_normalize::normalize_document(&mut root);
    let patched_legacy_version = super::patch_unsupported_version(&mut root);
    let images = take_images(&mut root);

    let files = assets.map(FolderImages::new);
    let changed = std::sync::atomic::AtomicBool::new(false);
    let nodes = split.convert(|batch| {
        let nodes: Result<Vec<Value>, _> = batch
            .iter()
            .map(|node| serde_json::from_str(node))
            .collect();
        // The steps below look for the nodes under a document.
        let mut part = serde_json::json!({});
        part["children"] = Value::Array(nodes.ok()?);
        let mut table = images.clone();
        if let Some(files) = &files {
            table.extend(files.resolve(&mut part)?);
        }
        if legacy_normalize::normalize_nodes(&mut part, &numbers) {
            changed.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        // A fresh id has to be free in the whole document.
        if missing_ids::has_missing_ids(&mut part) {
            return None;
        }
        let nodes = part["children"].take();
        let mut nodes: Vec<PenNode> =
            with_load_scope(table, || serde_json::from_value(nodes)).ok()?;
        // A repair is reported with the node's place in the document.
        let mut repairs = Vec::new();
        jian_ops_schema::motion_repair::repair_nodes(&mut nodes, "$", &mut repairs);
        repairs.is_empty().then_some(nodes)
    })?;
    // Last: a loaded document holds on to its thumbnails until one takes them.
    let mut loaded = super::load_str_with_preprocess("null", |value| *value = root).ok()?;
    split.fill(&mut loaded.value, nodes)?;
    normalized_legacy |= changed.into_inner();
    if let Some(found) = patched_legacy_version.as_deref() {
        super::log_best_effort_version(found);
    }
    Some(CanonicalLoad {
        loaded,
        compatibility: CompatibilityReport {
            normalized_legacy,
            patched_legacy_version,
            pen_dev: None,
            missing_images: Vec::new(),
        },
    })
}

/// Whether loading looks at nodes together, or at the document as a node.
fn needs_whole_document(root: &Value) -> bool {
    // Viewport writes are reported by their place in the document.
    root.get("responsive").and_then(Value::as_bool) == Some(true)
        // The child order is judged by all auto-layout frames.
        || legacy_normalize::is_legacy_figma_child_order_candidate(root)
        || root.get("type").is_some()
        // Taken by the images read from the folder.
        || root
            .get(IMAGES_KEY)
            .and_then(Value::as_object)
            .is_some_and(|images| images.keys().any(|id| id.starts_with(FILE_ID_PREFIX)))
}

/// The payloads of the `images` table, whose key stays: the loader lists
/// the document's keys in order.
fn take_images(root: &mut Value) -> ImageTable {
    let Some(images) = root.get_mut(IMAGES_KEY).filter(|images| images.is_object()) else {
        return ImageTable::new();
    };
    let images = std::mem::replace(images, serde_json::json!({}));
    let mut table = serde_json::json!({});
    table[IMAGES_KEY] = images;
    jian_ops_schema::image_table::take_image_table(&mut table)
}

/// The `data:` URL of a file, `None` for a missing one, once it was read.
type FileUrl = OnceLock<Option<Arc<str>>>;

/// The image files of the asset folder, each read once for all workers.
struct FolderImages<'a> {
    reader: AssetReader<'a>,
    read: Mutex<HashMap<String, Arc<FileUrl>>>,
}

impl<'a> FolderImages<'a> {
    fn new(reader: AssetReader<'a>) -> Self {
        Self {
            reader,
            read: Mutex::default(),
        }
    }

    fn data_url(&self, path: &str) -> Option<Arc<str>> {
        let slot = {
            let mut read = self.read.lock().unwrap_or_else(PoisonError::into_inner);
            match read.get(path) {
                Some(slot) => slot.clone(),
                None => read.entry(path.to_owned()).or_default().clone(),
            }
        };
        slot.get_or_init(|| asset_folder::file_data_url(path, self.reader).map(Arc::from))
            .clone()
    }

    /// [`asset_folder::resolve`] for some of the nodes: the payloads their
    /// slots refer to now. `None` when a file is missing, which is reported
    /// in the order of the whole document.
    fn resolve(&self, part: &mut Value) -> Option<Vec<(String, Arc<str>)>> {
        let mut missing = Vec::new();
        let table = asset_folder::reference_files(part, |path| self.data_url(path), &mut missing);
        asset_folder::inline_shader_files(
            part,
            |path| self.data_url(path).map(|url| url.to_string()),
            &mut missing,
        );
        missing.is_empty().then_some(table)
    }
}

#[cfg(test)]
#[path = "parallel_load_tests.rs"]
mod tests;
