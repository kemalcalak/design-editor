//! Publishing a `.de` file. Its images live in `<stem>.assets/`; the order
//! the two are written in is `de_pen_loader::folder_save`'s.

use super::atomic_file::create_sibling_temp;
use super::{commit_staged_document, DocIoError};

type DocumentFile = std::io::BufWriter<std::fs::File>;

/// Write a document through a sibling temp file so a crash mid-write doesn't
/// leave a half-written document on disk.
pub(super) fn write_document_file(
    path: &std::path::Path,
    write: impl FnOnce(&mut DocumentFile) -> std::io::Result<()>,
) -> Result<(), DocIoError> {
    let (tmp, file) = create_sibling_temp(path)?;
    let write_result = (|| {
        let mut writer = DocumentFile::with_capacity(1024 * 1024, file);
        write(&mut writer).map_err(|e| DocIoError::Io(e.to_string()))?;
        std::io::Write::flush(&mut writer).map_err(|e| DocIoError::Io(e.to_string()))?;
        drop(writer);
        commit_staged_document(&tmp, path)
    })();
    if write_result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_result
}

#[cfg(test)]
#[path = "asset_layout_tests.rs"]
mod tests;
