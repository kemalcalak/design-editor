//! `roxmltree` helpers that match elements by local name.
//!
//! PresentationML mixes the `p:`, `a:`, `r:`, `mc:` and vendor extension
//! namespaces, and writers are free to pick other prefixes. Matching the
//! local name keeps the walkers readable; the few places where two
//! namespaces share a local name (`p:txBody` vs `a:txBody` never appear in
//! the same parent) do not collide.

use de_util::nesting_depth::{NestingDepthError, MAX_NODE_DEPTH};
use roxmltree::{Document, Node, ParsingOptions};

use crate::error::PptxError;

/// Relationship-id attribute namespace (`r:embed`, `r:id`, `r:link`).
pub const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Elements a part may nest. The XML parser recurses per element, so this is
/// checked before it runs (#464). A group is one element level, or three
/// inside `mc:AlternateContent`; the rest is room for what a shape holds.
const MAX_XML_DEPTH: usize = 2 * MAX_NODE_DEPTH;

pub fn parse<'a>(src: &'a str, part: &str) -> Result<Document<'a>, PptxError> {
    if element_depth(src) > MAX_XML_DEPTH {
        return Err(PptxError::TooDeep(NestingDepthError));
    }
    let options = ParsingOptions {
        allow_dtd: false,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(src, options).map_err(|e| PptxError::Xml {
        part: part.to_string(),
        detail: e.to_string(),
    })
}

/// Deepest element nesting in `src`, without recursing. Malformed markup
/// gets some answer; rejecting it is the parser's job.
fn element_depth(src: &str) -> usize {
    let (mut depth, mut deepest) = (0usize, 0);
    let mut rest = src;
    while let Some(at) = rest.find('<') {
        rest = &rest[at..];
        let end = if rest.starts_with("<!--") {
            rest.find("-->")
        } else if rest.starts_with("<![CDATA[") {
            rest.find("]]>")
        } else if rest.starts_with("<?") {
            rest.find("?>")
        } else {
            let end = tag_end(rest);
            if rest.starts_with("</") {
                depth = depth.saturating_sub(1);
            } else if !rest.starts_with("<!") {
                deepest = deepest.max(depth + 1);
                if end.is_some_and(|end| !rest[..end].ends_with('/')) {
                    depth += 1;
                }
            }
            end
        };
        let Some(end) = end else { break };
        rest = &rest[end..];
    }
    deepest
}

/// Index of the `>` that closes the tag `src` starts with; one inside a
/// quoted attribute value does not.
fn tag_end(src: &str) -> Option<usize> {
    let mut quote = None;
    src.bytes().position(|byte| {
        match quote {
            Some(open) if byte == open => quote = None,
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None => return byte == b'>',
            Some(_) => {}
        }
        false
    })
}

pub fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

pub fn children<'a, 'i: 'a>(
    node: Node<'a, 'i>,
    name: &'a str,
) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    node.children()
        .filter(move |c| c.is_element() && c.tag_name().name() == name)
}

pub fn elements<'a, 'i: 'a>(node: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    node.children().filter(Node::is_element)
}

/// Follow a path of local names: `path(sp, &["nvSpPr", "nvPr", "ph"])`.
pub fn path<'a, 'i>(node: Node<'a, 'i>, names: &[&str]) -> Option<Node<'a, 'i>> {
    names.iter().try_fold(node, |at, name| child(at, name))
}

/// First descendant (depth-first, self excluded) with this local name.
pub fn descendant<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.descendants()
        .skip(1)
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

pub fn attr_i64(node: Node<'_, '_>, name: &str) -> Option<i64> {
    node.attribute(name)?.trim().parse().ok()
}

pub fn attr_f64(node: Node<'_, '_>, name: &str) -> Option<f64> {
    node.attribute(name)?.trim().parse().ok()
}

/// OOXML booleans: `1` / `true` / `on` and `0` / `false` / `off`.
pub fn attr_bool(node: Node<'_, '_>, name: &str) -> Option<bool> {
    match node.attribute(name)?.trim() {
        "1" | "true" | "on" => Some(true),
        "0" | "false" | "off" => Some(false),
        _ => None,
    }
}

/// A relationship-id attribute (`r:embed="rId2"`), namespace-checked
/// because `id` / `link` are also plain attribute names elsewhere.
pub fn rel_attr<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attribute((REL_NS, name))
}

/// Concatenated text of every `a:t` under `node`.
pub fn text_of(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "t")
        .filter_map(|n| n.text())
        .collect()
}

/// The animated attribute an `anim` names (`cBhvr/attrNameLst/attrName`).
pub fn anim_attribute(behaviour: Node<'_, '_>) -> String {
    path(behaviour, &["cBhvr", "attrNameLst", "attrName"])
        .and_then(|n| n.text())
        .unwrap_or("")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn element_depth_counts_open_elements_only() {
        assert_eq!(element_depth(""), 0);
        assert_eq!(element_depth("<?xml version='1.0'?><a/>"), 1);
        assert_eq!(element_depth("<a><b/><b></b><b><c/></b></a>"), 3);
        assert_eq!(element_depth(r#"<a t="/>" u='>'><b v="<"/></a>"#), 2);
        assert_eq!(
            element_depth("<a><!-- <x><y> --><![CDATA[<x><y>]]><b/></a>"),
            2
        );
        assert_eq!(element_depth("<a><b"), 2);
    }

    /// The deepest accepted part parses on the desktop's main thread.
    #[test]
    fn a_part_at_the_limit_parses_and_a_deeper_one_is_refused() {
        let nested = |depth: usize| "<a>".repeat(depth) + &"</a>".repeat(depth);
        std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                assert!(parse(&nested(MAX_XML_DEPTH), "part").is_ok());
                for depth in [MAX_XML_DEPTH + 1, 200_000] {
                    assert_eq!(
                        parse(&nested(depth), "part").map(|_| ()),
                        Err(PptxError::TooDeep(NestingDepthError))
                    );
                }
            })
            .expect("spawn")
            .join()
            .expect("must not overflow the stack");
    }
}
