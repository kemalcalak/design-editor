//! The font families a document names, read in one pass over its nodes.
//!
//! Opening a file, every undo and every redo look for missing fonts. Boards
//! are read on their own and added up, on several cores when there are
//! many: a font scan visits every character of every text.

use std::collections::BTreeMap;

use jian_ops_schema::font_plan::FontPlan;
use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;
use serde_json::Value;

use crate::document_copy::PARALLEL_ROOTS;
use crate::pen_node_ext::PenNodeExt;
use crate::workers::on_workers;

/// What the texts of a document ask for.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct DocumentFonts {
    /// Text runs per authored family stack, as [`FontPlan`] counts them.
    pub(crate) runs: BTreeMap<String, u32>,
    /// Stacks written in instance overrides, in document order. They are no
    /// text nodes, so [`FontPlan`] leaves them out.
    pub(crate) override_stacks: Vec<String>,
}

impl DocumentFonts {
    pub(crate) fn scan(doc: &PenDocument) -> Self {
        let pages = doc.pages.iter().flatten().flat_map(|page| &page.children);
        let roots: Vec<&PenNode> = doc.children.iter().chain(pages).collect();
        let parts = on_workers(roots.len() >= PARALLEL_ROOTS, roots, |root| {
            let mut part = Self::default();
            for (family, usage) in FontPlan::scan_subtree(root).families() {
                part.runs.insert(family.to_owned(), usage.run_count);
            }
            scan_overrides(root, &mut part.override_stacks);
            part
        });
        let mut fonts = Self::default();
        for part in parts {
            for (family, runs) in part.runs {
                *fonts.runs.entry(family).or_default() += runs;
            }
            fonts.override_stacks.extend(part.override_stacks);
        }
        fonts
    }
}

fn scan_overrides(node: &PenNode, stacks: &mut Vec<String>) {
    if let PenNode::Ref(reference) = node {
        for value in reference.descendants.iter().flat_map(BTreeMap::values) {
            scan_json(value, stacks);
        }
    }
    for child in node.children().into_iter().flatten() {
        scan_overrides(child, stacks);
    }
}

fn scan_json(value: &Value, stacks: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            for (key, value) in object {
                if key == "fontFamily" {
                    if let Some(family) = value.as_str() {
                        stacks.push(family.to_string());
                    }
                } else {
                    scan_json(value, stacks);
                }
            }
        }
        Value::Array(values) => {
            for value in values {
                scan_json(value, stacks);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Boards on two pages and under the document, with styled text, form
    /// fields and nested override stacks.
    #[test]
    fn boards_add_up_to_the_scan_of_the_whole_document() {
        let board = |n: usize| {
            json!({"type": "frame", "id": format!("b{n}"), "children": [
                {"type": "text", "id": format!("b{n}t"), "content": "Aé", "fontFamily": format!("F{}", n % 5)},
                {"type": "text", "id": format!("b{n}s"), "fontFamily": "Inter", "content": [
                    {"text": "x"}, {"text": "y", "fontFamily": "Mono, serif"}, {"text": ""}]},
                {"type": "text_input", "id": format!("b{n}i"), "placeholder": "Name"},
                {"type": "ref", "id": format!("b{n}r"), "ref": "b0", "descendants": {
                    "b0t": {"fontFamily": format!("O{n}")},
                    "b0s": {"content": [{"text": "z", "fontFamily": "Deep"}]}}}
            ]})
        };
        for count in [2, 90] {
            let boards = |from: usize| (from..from + count).map(board).collect::<Vec<_>>();
            let doc: PenDocument = serde_json::from_value(json!({
                "version": "1.0.0", "children": boards(0),
                "pages": [{"id": "p", "name": "P", "children": boards(count)}]
            }))
            .expect("document");
            let fonts = DocumentFonts::scan(&doc);
            let whole: BTreeMap<String, u32> = FontPlan::scan(&doc)
                .families()
                .map(|(family, usage)| (family.to_owned(), usage.run_count))
                .collect();
            assert_eq!(fonts.runs, whole);
            let stacks: Vec<String> = (0..2 * count)
                .flat_map(|n| ["Deep".to_owned(), format!("O{n}")])
                .collect();
            assert_eq!(fonts.override_stacks, stacks);
        }
    }
}
