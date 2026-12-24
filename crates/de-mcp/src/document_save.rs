//! Document save tool used by the Rust HTTP CLI transport.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use de_editor_core::shared_state::SharedState;
use de_pen_loader::asset_folder::{replace_document, AssetFolderError};
use jian_ops_schema::image_thumbs::ImageThumbSnapshot;

use super::{McpTool, ToolErrorCode, ToolOutcome};

pub struct SaveDocument {
    state: SharedState,
    /// The same metadata desktop Save writes, so an MCP save keeps the
    /// scenario, pinned style guide and library links too.
    meta: de_pen_loader::EditorMeta,
    /// The document's own thumbnails (#469), never another file's.
    thumbnails: ImageThumbSnapshot,
}

impl McpTool for SaveDocument {
    fn name(&self) -> &str {
        "save_document"
    }

    fn call(&self, args: &BTreeMap<String, String>) -> ToolOutcome {
        let Some(path) = target_path(args.get("filePath").map(String::as_str)) else {
            return ToolOutcome::Err(
                ToolErrorCode::MissingArgument,
                "filePath is required".into(),
            );
        };
        if !de_util::document_file::is_document_path(&path) {
            return ToolOutcome::Err(
                ToolErrorCode::InvalidArgument,
                format!(
                    "filePath must name a {} document: {}",
                    de_util::document_file::SUFFIX,
                    path.display()
                ),
            );
        }
        // `singleFile: true` keeps every image embedded, for sharing; the
        // default is the folder layout (`<stem>.assets/`).
        let single_file = match args.get("singleFile").map(String::as_str) {
            None | Some("false") => false,
            Some("true") => true,
            Some(other) => {
                return ToolOutcome::Err(
                    ToolErrorCode::InvalidArgument,
                    format!("singleFile must be true or false, got {other}"),
                );
            }
        };
        let written = if single_file {
            self.write_single_file(&path)
        } else {
            de_pen_loader::folder_save::save(
                &path,
                &self.state.doc,
                &self.thumbnails,
                &self.meta,
                |source| replace_document(&path, |file| Ok(source.write_to(file)?)),
            )
        };
        if let Err(e) = written {
            return ToolOutcome::Err(
                ToolErrorCode::ToolFailed,
                format!("save document failed: {e}"),
            );
        }
        let mut out = BTreeMap::new();
        out.insert("ok".into(), "true".into());
        out.insert(
            "filePath".into(),
            de_util::display_path::display_path(&path),
        );
        ToolOutcome::Ok(out)
    }
}

impl SaveDocument {
    /// One self-contained file, streamed from the typed document. An
    /// existing file is replaced only once the new one is complete, and
    /// otherwise treated as by a plain write: links are written through, a
    /// read-only file is refused and the permissions stay.
    fn write_single_file(&self, path: &Path) -> Result<(), AssetFolderError> {
        let path = follow_links(path)?;
        let permissions = match std::fs::OpenOptions::new().write(true).open(&path) {
            Ok(existing) => Some(existing.metadata()?.permissions()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        replace_document(&path, |file| {
            // Before the content, which the old file may have kept private.
            if let Some(permissions) = permissions {
                if file.get_ref().metadata()?.permissions() != permissions {
                    file.get_ref().set_permissions(permissions)?;
                }
            }
            jian_ops_schema::image_table::write_document_with_extension(
                file,
                &self.state.doc,
                &self.thumbnails,
                "editorMeta",
                &self.meta,
            )?;
            Ok(())
        })
    }
}

/// The file a write to `path` lands in, which need not exist yet.
fn follow_links(path: &Path) -> std::io::Result<PathBuf> {
    let mut path = path.to_path_buf();
    // As many as Linux follows.
    for _ in 0..40 {
        match std::fs::read_link(&path) {
            Ok(target) => path = path.parent().unwrap_or(Path::new("")).join(target),
            Err(_) => return Ok(path),
        }
    }
    Err(std::io::Error::other("too many symbolic links"))
}

/// The `save_document` snapshot for a call that will write `file_path` (the
/// request's `filePath` argument): library links are written relative to
/// that file's folder, as the host's own Save writes them. Without a
/// target they are written absolute, and the next open makes them
/// relative again. Nothing is serialized before the call.
pub fn save_document_snapshot_to(
    state: impl Into<SharedState>,
    file_path: Option<&str>,
) -> SaveDocument {
    let state = state.into();
    let target = target_path(file_path);
    SaveDocument {
        meta: de_pen_loader::EditorMeta {
            libraries: de_pen_loader::links_for_document(&state, target.as_deref()),
            ..de_pen_loader::EditorMeta::from_state(&state)
        },
        thumbnails: state.image_thumbs.snapshot(),
        state,
    }
}

/// The file a `filePath` argument names. The snapshot (for its library
/// links) and the call (for the write) both resolve it here, so the links
/// are relative to the folder the file lands in.
fn target_path(raw: Option<&str>) -> Option<PathBuf> {
    raw.filter(|path| !path.trim().is_empty()).map(resolve_path)
}

fn resolve_path(raw: &str) -> PathBuf {
    let path = PathBuf::from(raw);
    if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}
