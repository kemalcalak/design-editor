//! What an integration would bring in, checked before it is written (#511).
//!
//! Two branches that each nest a design a little can merge, or one arrive by
//! pull, into a document past the nesting limit, which the editor refuses to
//! open. The merged tree is known before anything is checked out, so the
//! documents it changes are read from the object store and a refusal leaves
//! the working files, the branch and the index alone.

use std::path::Path;

use de_util::nesting_depth::{json_depth_unlimited, NestingDepthError};
use git2::{Oid, Repository, Tree};

use crate::{GitError, GitRepo};

/// Whether the text of a document nests inside the limit. Only the loader
/// can tell for certain, and this crate does not know the format, so the
/// host passes it in.
pub type DocumentDepthCheck = fn(&str) -> Result<(), NestingDepthError>;

impl GitRepo {
    /// A handle to the same repository that refuses to merge or pull a
    /// document `check` rejects.
    pub fn with_document_check(&self, check: DocumentDepthCheck) -> GitRepo {
        GitRepo {
            document_check: Some(check),
            ..self.clone()
        }
    }

    /// Check every document `merged` holds in another version than the
    /// commit `ours`. One that is already as deep on our side is no reason to
    /// refuse: the merge makes nothing worse, and may be what brings the
    /// rest. Cost: the tree diff, and reading the documents that changed.
    pub(crate) fn check_merged_documents(
        &self,
        repo: &Repository,
        ours: Oid,
        merged: &Tree<'_>,
    ) -> Result<(), GitError> {
        let Some(check) = self.document_check else {
            return Ok(());
        };
        let ours = repo.find_commit(ours)?.tree()?;
        let diff = repo.diff_tree_to_tree(Some(&ours), Some(merged), None)?;
        for delta in diff.deltas() {
            let file = delta.new_file();
            let Some(path) = file.path().filter(|path| is_document(path)) else {
                continue;
            };
            // A deleted file, or a submodule at that path, has no blob.
            let Ok(blob) = repo.find_blob(file.id()) else {
                continue;
            };
            let Ok(text) = std::str::from_utf8(blob.content()) else {
                continue;
            };
            let Err(error) = check(text) else {
                continue;
            };
            let ours = repo.find_blob(delta.old_file().id()).ok();
            let ours = ours.as_ref().map(|blob| blob.content());
            let as_deep = ours
                .and_then(|ours| std::str::from_utf8(ours).ok())
                .is_some_and(|ours| {
                    check(ours).is_err() && json_depth_unlimited(ours) >= json_depth_unlimited(text)
                });
            if !as_deep {
                return Err(GitError::TooDeep {
                    path: path.to_path_buf(),
                    error,
                });
            }
        }
        Ok(())
    }

    /// [`Self::check_merged_documents`] of the commit `target`, which the
    /// branch at `ours` would fast-forward to.
    pub(crate) fn check_commit_documents(
        &self,
        repo: &Repository,
        ours: Oid,
        target: Oid,
    ) -> Result<(), GitError> {
        self.check_merged_documents(repo, ours, &repo.find_commit(target)?.tree()?)
    }

    /// [`Self::check_merged_documents`] of what merging `target` into `ours`
    /// gives, computed in memory: `git merge` writes the files first. A
    /// conflicted merge is checked when it is completed.
    pub(crate) fn check_merge_documents(
        &self,
        repo: &Repository,
        ours: Oid,
        target: Oid,
    ) -> Result<(), GitError> {
        if self.document_check.is_none() {
            return Ok(());
        }
        let theirs = repo.find_commit(target)?;
        let mut merged = repo.merge_commits(&repo.find_commit(ours)?, &theirs, None)?;
        if merged.has_conflicts() {
            return Ok(());
        }
        let tree = repo.find_tree(merged.write_tree_to(repo)?)?;
        self.check_merged_documents(repo, ours, &tree)
    }
}

fn is_document(path: &Path) -> bool {
    de_util::document_file::is_document_path(path)
}

#[cfg(test)]
#[path = "merge_check_tests.rs"]
mod tests;
