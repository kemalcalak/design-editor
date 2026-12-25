//! Branch merges of real documents against the nesting limit (#511).

use super::*;
use std::process::Command;

/// Frames inside each other, one line to open and one to close each, so
/// that git merges edits of different levels on its own.
fn document(ids: &[String]) -> String {
    let open: String = ids
        .iter()
        .map(|id| {
            format!(
                "{{\"type\":\"frame\",\"id\":\"{id}\",\"width\":9,\"height\":9,\"children\":[\n"
            )
        })
        .collect();
    let close: String = ids
        .iter()
        .rev()
        .map(|id| format!("],\"name\":\"{id}\"}}\n"))
        .collect();
    format!("{{\"version\":\"1.0.0\",\"children\":[\n{open}{close}]}}\n")
}

fn levels(prefix: &str, count: usize) -> Vec<String> {
    (0..count).map(|level| format!("{prefix}{level}")).collect()
}

#[test]
fn the_check_is_the_loaders_own() {
    let at = |depth| check_document_depth(&document(&levels("f", depth)));
    assert_eq!(at(1), Ok(()));
    assert_eq!(at(MAX_NODE_DEPTH), Ok(()));
    assert_eq!(at(MAX_NODE_DEPTH + 1), Err(NestingDepthError));
    assert_eq!(at(5_000), Err(NestingDepthError));
    assert_eq!(check_document_depth("no document"), Ok(()));
}

/// Ours wraps a deep design from outside, theirs adds to its inside: each
/// opens, both together would not.
#[test]
fn a_merge_past_the_limit_is_refused_whole() {
    let dir = std::env::temp_dir().join(format!("de-deep-merge-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = GitRepo::init(&dir).expect("git init");
    let git = |args: &[&str]| {
        let output = Command::new("git").arg("-C").arg(&dir).args(args).output();
        let output = output.expect("git runs");
        assert!(output.status.success(), "{args:?}: {output:?}");
    };
    git(&["config", "user.email", "t@design-editor.dev"]);
    git(&["config", "user.name", "OP Test"]);
    let file = dir.join("design.de");
    let commit = |parts: [Vec<String>; 3]| {
        let source = document(&parts.concat());
        assert_eq!(check_document_depth(&source), Ok(()), "each side opens");
        std::fs::write(&file, source).expect("write");
        repo.stage_all().expect("stage");
        repo.commit("step").expect("commit");
    };
    let base = || levels("f", MAX_NODE_DEPTH - 3);
    commit([vec![], base(), vec![]]);
    git(&["checkout", "-b", "theirs"]);
    commit([vec![], base(), levels("inner", 2)]);
    git(&["checkout", "main"]);
    commit([levels("outer", 2), base(), vec![]]);

    let mut session = GitSession::new();
    session.rebind(Some(&file));
    let before = std::fs::read_to_string(&file).expect("read");
    let log = session.recent_commits(9).len();
    let resolved = MergeResolveState {
        branch: "theirs".into(),
        files: Vec::new(),
    };
    for result in [
        session.merge_branch("theirs"),
        session.merge_branch_resolved(&resolved),
    ] {
        match result {
            Some(Err(GitError::TooDeep { path, .. })) => {
                assert_eq!(path, Path::new("design.de"));
            }
            other => panic!("expected the limit, got {other:?}"),
        }
        assert_eq!(std::fs::read_to_string(&file).expect("read"), before);
        assert_eq!(session.recent_commits(9).len(), log);
        assert!(!session.repo().expect("bound").is_merging());
        assert!(session.status().expect("status").is_clean());
    }
    let _ = std::fs::remove_dir_all(&dir);
}
