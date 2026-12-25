//! Merges and pulls that would bring in a document past the limit.

use std::process::Command;

use super::NestingDepthError;
use crate::tests::{clone_for_test, git_available, unique_temp_dir, TempRepo};
use crate::{GitError, GitRepo, MergeOutcome};

/// Stands in for the loader: more than two brackets in a row is too deep.
fn check(src: &str) -> Result<(), NestingDepthError> {
    if src.contains("[[[") {
        Err(NestingDepthError)
    } else {
        Ok(())
    }
}

fn head(repo: &GitRepo) -> String {
    let git = repo.open().expect("open");
    let commit = git.head().expect("head").peel_to_commit().expect("commit");
    commit.id().to_string()
}

fn commit(repo: &TempRepo, name: &str, content: &str) {
    repo.write(name, content);
    repo.repo.stage_all().expect("stage");
    repo.repo.commit(name).expect("commit");
}

/// Assert `result` refuses `a.de` and `repo` is at `before` with `content`.
fn assert_untouched<T: std::fmt::Debug>(
    repo: &GitRepo,
    result: Result<T, GitError>,
    (before, content): (&str, &str),
) {
    let error = result.expect_err("refused");
    assert!(
        matches!(&error, GitError::TooDeep { path, .. } if path.ends_with("a.de")),
        "{error}"
    );
    assert!(error.to_string().contains("nests deeper than 128 levels"));
    assert_eq!(error.i18n_detail(), "a.de");
    assert_eq!(head(repo), before);
    assert!(!repo.is_merging());
    assert!(repo.status().expect("status").is_clean());
    let file = std::fs::read_to_string(repo.workdir().join("a.de")).expect("read");
    assert_eq!(file, content);
}

/// Both sides wrap the middle line in one more bracket, far enough apart for
/// git to merge them on its own.
const BASE: &str = "\n1\n2\n3\n[x]\n4\n5\n6\n";

fn diverged(tag: &str) -> Option<TempRepo> {
    let repo = TempRepo::new(tag)?;
    commit(&repo, "a.de", BASE);
    repo.repo.run(&["checkout", "-b", "deep"]).expect("branch");
    commit(&repo, "a.de", &BASE.replace("[x]", "[[[x]]]"));
    repo.repo.run(&["checkout", "main"]).expect("back");
    commit(&repo, "other.txt", "[[[ is no document");
    Some(repo)
}

#[test]
fn a_clean_merge_past_the_limit_changes_nothing() {
    let Some(repo) = diverged("deep-merge") else {
        return;
    };
    let checked = repo.repo.with_document_check(check);
    let before = head(&checked);
    let at = (before.as_str(), BASE);
    assert_untouched(&checked, checked.merge("deep"), at);
    let isolated = checked.merge_branch_isolated("deep", |_, _, _, _| None);
    assert_untouched(&checked, isolated, at);
    // The handle that carries credentials checks too.
    let authed = checked.with_auth_env(Vec::new());
    assert_untouched(&checked, authed.merge("deep"), at);
    // Without a check the merge goes through as before.
    let merged = repo.repo.merge("deep").expect("merges");
    assert_eq!(merged, MergeOutcome::Merge);
}

/// A document of ours that is already too deep is no reason to keep the rest
/// out, unless the merge would nest it deeper.
#[test]
fn a_document_already_as_deep_on_our_side_does_not_block() {
    for (theirs, merges) in [("[[[x]]] ", true), ("[[x]]", true), ("[[[[x]]]]", false)] {
        let Some(repo) = TempRepo::new(&format!("deep-ours-{}", theirs.len())) else {
            return;
        };
        commit(&repo, "a.de", "[[[x]]]");
        repo.repo.run(&["checkout", "-b", "other"]).expect("branch");
        commit(&repo, "a.de", theirs);
        repo.repo.run(&["checkout", "main"]).expect("back");
        commit(&repo, "b.txt", "ours");
        let checked = repo.repo.with_document_check(check);
        assert_eq!(checked.merge("other").is_ok(), merges, "{theirs}");
    }
}

#[test]
fn a_fast_forward_past_the_limit_changes_nothing() {
    let Some(repo) = TempRepo::new("deep-ff") else {
        return;
    };
    commit(&repo, "a.de", BASE);
    repo.repo.run(&["checkout", "-b", "deep"]).expect("branch");
    commit(&repo, "a.de", "[[[x]]]");
    repo.repo.run(&["checkout", "main"]).expect("back");
    let checked = repo.repo.with_document_check(check);
    let before = head(&checked);
    let at = (before.as_str(), BASE);
    assert_untouched(&checked, checked.merge("deep"), at);
    let isolated = checked.merge_branch_isolated("deep", |_, _, _, _| None);
    assert_untouched(&checked, isolated, at);
}

#[test]
fn a_resolved_conflict_past_the_limit_changes_nothing() {
    let Some(repo) = TempRepo::new("deep-resolved") else {
        return;
    };
    commit(&repo, "a.de", "[x]");
    repo.repo
        .run(&["checkout", "-b", "theirs"])
        .expect("branch");
    commit(&repo, "a.de", "[[x]]");
    repo.repo.run(&["checkout", "main"]).expect("back");
    commit(&repo, "a.de", "[[y]]");
    let checked = repo.repo.with_document_check(check);
    let before = head(&checked);
    let merge = |content: &'static str| {
        checked.merge_branch_isolated("theirs", move |_, _, _, _| Some(content.to_string()))
    };
    assert_untouched(&checked, merge("[[[y]]]"), (&before, "[[y]]"));

    // Resolved in the working tree: the merge stays open, to resolve again.
    assert_eq!(
        checked.merge("theirs").expect("runs"),
        MergeOutcome::Conflict
    );
    repo.write("a.de", "[[[y]]]");
    checked
        .mark_resolved(std::path::Path::new("a.de"))
        .expect("mark");
    let error = checked.complete_merge().expect_err("refused");
    assert!(matches!(error, GitError::TooDeep { .. }), "{error}");
    assert!(checked.is_merging());
    assert_eq!(head(&checked), before);
    repo.write("a.de", "[[z]]");
    checked
        .mark_resolved(std::path::Path::new("a.de"))
        .expect("mark");
    checked.complete_merge().expect("fits");
    assert!(!checked.is_merging());
}

#[test]
fn a_pull_past_the_limit_changes_nothing() {
    if !git_available() {
        return;
    }
    let remote = unique_temp_dir("deep-pull-remote");
    Command::new("git")
        .args(["init", "--bare", "--initial-branch=main"])
        .arg(&remote)
        .output()
        .expect("init bare remote");
    let (ours_dir, ours) = clone_for_test(&remote, "deep-pull-ours");
    std::fs::write(ours_dir.join("a.de"), BASE).expect("write");
    ours.stage_all().expect("stage");
    ours.commit("init").expect("commit");
    ours.run(&["push", "-u", "origin", "main"]).expect("push");
    let (theirs_dir, theirs) = clone_for_test(&remote, "deep-pull-theirs");
    std::fs::write(theirs_dir.join("a.de"), "[[[x]]]").expect("write");
    theirs.stage_all().expect("stage");
    theirs.commit("deeper").expect("commit");
    theirs.push().expect("push");

    let checked = ours.with_document_check(check);
    let before = head(&checked);
    assert_untouched(&checked, checked.pull(), (&before, BASE));

    // And with a commit of our own in between.
    std::fs::write(ours_dir.join("b.de"), "[]").expect("write");
    ours.stage_all().expect("stage");
    ours.commit("ours").expect("commit");
    let before = head(&checked);
    assert_untouched(&checked, checked.pull(), (&before, BASE));
    for dir in [remote, ours_dir, theirs_dir] {
        let _ = std::fs::remove_dir_all(dir);
    }
}
