//! Recent-file bookkeeping on [`EditorUiState`] (#487).
//!
//! The stored list is the user's history: nothing prunes it on launch or
//! because a file cannot be found. A design whose file is not there is
//! hidden from every surface that lists recents (Home, the File menu, the
//! palette) and comes back by itself once the file is. The hosts own the
//! file check and report the result through [`EditorUiState::set_missing_recent`];
//! every index a surface hands back (`OpenRecent(i)`) counts the
//! *visible* entries only.

use super::{EditorUiState, RecentFile, RECENT_FILE_CAP};
use de_util::document_file::{is_document_path, is_pen_dev_path, is_pptx_path, EXTENSION};
use std::collections::BTreeSet;
use std::path::Path;

impl EditorUiState {
    pub fn touch_recent_file(&mut self, path: String, modified_at: u64) {
        self.recent_files.retain(|recent| recent.path != path);
        // A file just opened or saved is there by definition.
        self.missing_recent.remove(&path);
        self.recent_files
            .insert(0, RecentFile { path, modified_at });
        self.recent_files.truncate(RECENT_FILE_CAP);
    }

    pub fn remove_recent_file(&mut self, path: &str) -> bool {
        let before = self.recent_files.len();
        self.recent_files.retain(|recent| recent.path != path);
        self.missing_recent.remove(path);
        self.recent_files.len() != before
    }

    /// Tidy the stored list once after the settings load. An entry with an
    /// extension that does not open (`.op` from before the `.de` rename)
    /// moves to its `.de` sibling when that exists, and a duplicate keeps
    /// the newest one. **Nothing is dropped for a missing file**: an entry
    /// whose file cannot be found stays (it is hidden at display time).
    /// `exists` is the host's file check. Returns whether the list changed.
    pub fn reconcile_recent_files(&mut self, exists: impl Fn(&Path) -> bool) -> bool {
        let before = std::mem::take(&mut self.recent_files);
        for recent in &before {
            let path = Path::new(&recent.path);
            let target = if is_document_path(path) || is_pen_dev_path(path) || is_pptx_path(path) {
                path.to_path_buf()
            } else {
                let sibling = path.with_extension(EXTENSION);
                if exists(&sibling) {
                    sibling
                } else {
                    path.to_path_buf()
                }
            };
            let target_s = target.to_string_lossy().into_owned();
            if self.recent_files.iter().any(|kept| kept.path == target_s) {
                continue;
            }
            self.recent_files.push(RecentFile {
                path: target_s,
                modified_at: recent.modified_at,
            });
        }
        self.recent_files != before
    }

    /// The recent files a surface lists: the stored order, minus the ones
    /// whose file was not found. Allocation-free.
    pub fn visible_recent(&self) -> impl Iterator<Item = &RecentFile> {
        self.recent_files
            .iter()
            .filter(|recent| !self.missing_recent.contains(&recent.path))
    }

    /// [`Self::visible_recent`] as a list, for page slicing and counts.
    pub fn visible_recent_files(&self) -> Vec<&RecentFile> {
        self.visible_recent().collect()
    }

    /// The `index`-th visible recent file.
    pub fn visible_recent_at(&self, index: usize) -> Option<&RecentFile> {
        self.visible_recent().nth(index)
    }

    /// Replace the set of paths the host could not find (only entries of
    /// the stored list are kept). Returns whether it changed.
    pub fn set_missing_recent(&mut self, missing: BTreeSet<String>) -> bool {
        let missing: BTreeSet<String> = missing
            .into_iter()
            .filter(|path| self.recent_files.iter().any(|recent| &recent.path == path))
            .collect();
        if missing == self.missing_recent {
            return false;
        }
        self.missing_recent = missing;
        true
    }

    /// Hide one entry that failed to open, until the host's next check
    /// finds its file readable.
    pub fn mark_recent_missing(&mut self, path: &str) {
        self.missing_recent.insert(path.to_string());
    }
}
