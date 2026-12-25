//! A document's source taken apart at its top-level nodes, so that they can
//! be parsed on several cores.
//!
//! Only brackets, strings and the keys on the way to the nodes are looked
//! at. Whether the pieces are JSON is the parser's business: when the text
//! with empty node lists parses and so does every node, the source is
//! exactly their combination.

use std::ops::Range;

use crate::editor_meta::{skip_ws, string_end, value_end};

/// Where a list of nodes belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ListOwner {
    Document,
    Page(usize),
}

pub(super) struct SplitSource<'a> {
    /// The source with every node list empty.
    pub(super) skeleton: String,
    /// The node lists in text order.
    pub(super) lists: Vec<(ListOwner, Vec<&'a str>)>,
}

/// `None` for a source that has to be read whole: not an object, cut off,
/// or with a key on the way to the nodes that is escaped or repeated.
pub(super) fn split(src: &str) -> Option<SplitSource<'_>> {
    let bytes = src.as_bytes();
    // Where each list is, brackets included, and the nodes in it.
    let mut found: Vec<(ListOwner, Range<usize>, Vec<Range<usize>>)> = Vec::new();
    let start = skip_ws(bytes, 0);
    members(src, start, &["children", "pages"], &mut |key, value| {
        if key == "children" {
            let nodes = elements(bytes, value.start)?;
            found.push((ListOwner::Document, value, nodes));
            return Some(());
        }
        for (index, page) in elements(bytes, value.start)?.into_iter().enumerate() {
            if bytes[page.start] != b'{' {
                continue;
            }
            members(src, page.start, &["children"], &mut |_, value| {
                let nodes = elements(bytes, value.start)?;
                found.push((ListOwner::Page(index), value, nodes));
                Some(())
            })?;
        }
        Some(())
    })?;

    let mut skeleton = String::new();
    let mut at = 0;
    let mut lists = Vec::with_capacity(found.len());
    for (owner, range, nodes) in found {
        skeleton.push_str(&src[at..range.start]);
        skeleton.push_str("[]");
        at = range.end;
        lists.push((owner, nodes.into_iter().map(|node| &src[node]).collect()));
    }
    skeleton.push_str(&src[at..]);
    Some(SplitSource { skeleton, lists })
}

/// Call `visit` for every member of the object at `start` that is named in
/// `wanted` and holds an array.
fn members(
    src: &str,
    start: usize,
    wanted: &[&str],
    visit: &mut dyn FnMut(&str, Range<usize>) -> Option<()>,
) -> Option<()> {
    let bytes = src.as_bytes();
    if bytes.get(start) != Some(&b'{') {
        return None;
    }
    let mut seen = Vec::new();
    let mut at = skip_ws(bytes, start + 1);
    if bytes.get(at) == Some(&b'}') {
        return Some(());
    }
    loop {
        let key_end = string_end(bytes, at)?;
        let key = &src[at + 1..key_end - 1];
        if key.contains('\\') {
            return None;
        }
        at = skip_ws(bytes, key_end);
        if bytes.get(at) != Some(&b':') {
            return None;
        }
        let value = skip_ws(bytes, at + 1);
        let end = value_end(bytes, value)?;
        if wanted.contains(&key) {
            if seen.contains(&key) {
                return None;
            }
            seen.push(key);
            if bytes[value] == b'[' {
                visit(key, value..end)?;
            }
        }
        at = skip_ws(bytes, end);
        match bytes.get(at)? {
            b',' => at = skip_ws(bytes, at + 1),
            b'}' => return Some(()),
            _ => return None,
        }
    }
}

/// The elements of the array at `start`. A scalar, which no node or page
/// is, gives `None`.
fn elements(bytes: &[u8], start: usize) -> Option<Vec<Range<usize>>> {
    let mut found = Vec::new();
    let mut at = skip_ws(bytes, start + 1);
    if bytes.get(at) == Some(&b']') {
        return Some(found);
    }
    loop {
        if !matches!(bytes.get(at)?, b'{' | b'[') {
            return None;
        }
        let end = value_end(bytes, at)?;
        found.push(at..end);
        at = skip_ws(bytes, end);
        match bytes.get(at)? {
            b',' => at = skip_ws(bytes, at + 1),
            b']' => return Some(found),
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nodes_leave_an_empty_list_each() {
        let src = r#" {"version":"1", "pages" : [ {"id":"a","children":[ {"b":"]"} ,{}]},
            {"id":"n","children":null}, {"children":[],"x":{"children":[1]}}],
            "children":[{"c":[[1],"\""]}] } "#;
        let split = split(src).expect("splits");
        assert_eq!(
            split.skeleton,
            r#" {"version":"1", "pages" : [ {"id":"a","children":[]},
            {"id":"n","children":null}, {"children":[],"x":{"children":[1]}}],
            "children":[] } "#
        );
        assert_eq!(
            split.lists,
            [
                (ListOwner::Page(0), vec![r#"{"b":"]"}"#, "{}"]),
                (ListOwner::Page(2), vec![]),
                (ListOwner::Document, vec![r#"{"c":[[1],"\""]}"#]),
            ]
        );
    }

    #[test]
    fn a_source_that_could_mean_something_else_is_left_whole() {
        for src in [
            "",
            "[]",
            r#"{"children":[{}"#,
            r#"{"children":[{}],"children":[]}"#,
            r#"{"ch\u0069ldren":[{}]}"#,
            r#"{"pages":[{"children":[],"children":[]}]}"#,
            r#"{"children":[{},]}"#,
            r#"{"children":[1]}"#,
            r#"{"children":[{}] "a":1}"#,
            r#"{"children":[{]}]}"#,
        ] {
            assert!(split(src).is_none(), "{src}");
        }
    }
}
