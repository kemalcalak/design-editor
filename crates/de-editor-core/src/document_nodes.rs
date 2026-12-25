//! A document as its fields and its top-level nodes, for work that takes
//! the nodes one by one on several cores (writing a save).

use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;

use crate::history_snapshot::{strip_children, SharedDoc};
use crate::pen_node_ext::PenNodeExt;

/// Below this many nodes one thread is as fast.
const LARGE_NODES: usize = 2_000;

/// A borrowed document taken apart: everything but the nodes, and the
/// nodes of each list.
pub struct DocumentNodes<'a> {
    skeleton: PenDocument,
    /// One list per page, then the document's own.
    lists: Vec<NodeList<'a>>,
}

/// The children of a page or of the document itself.
pub struct NodeList<'a> {
    pub is_page: bool,
    pub nodes: Vec<&'a PenNode>,
}

impl<'a> DocumentNodes<'a> {
    fn new(
        skeleton: PenDocument,
        pages: impl Iterator<Item = Vec<&'a PenNode>>,
        root: Vec<&'a PenNode>,
    ) -> Self {
        let mut lists: Vec<NodeList> = pages
            .map(|nodes| NodeList {
                is_page: true,
                nodes,
            })
            .collect();
        lists.push(NodeList {
            is_page: false,
            nodes: root,
        });
        Self { skeleton, lists }
    }

    /// The document with every list of nodes empty.
    pub fn skeleton(&self) -> &PenDocument {
        &self.skeleton
    }

    /// The node lists in the order the serialized document holds them:
    /// each page's, then the document's own.
    pub fn lists_in_text_order(&self) -> impl Iterator<Item = &NodeList<'a>> {
        self.lists.iter()
    }

    /// Whether work on the nodes is worth starting threads for.
    pub fn is_large(&self) -> bool {
        let mut left = LARGE_NODES;
        self.lists
            .iter()
            .flat_map(|list| &list.nodes)
            .any(|node| !take_nodes(node, &mut left))
    }
}

/// Count `node`'s subtree off `left`; `false` once nothing is left.
fn take_nodes(node: &PenNode, left: &mut usize) -> bool {
    *left = left.saturating_sub(1);
    *left > 0
        && node
            .children()
            .into_iter()
            .flatten()
            .all(|child| take_nodes(child, left))
}

impl<'a> From<&'a PenDocument> for DocumentNodes<'a> {
    fn from(doc: &'a PenDocument) -> Self {
        Self::new(
            strip_children(doc),
            doc.pages
                .iter()
                .flatten()
                .map(|page| page.children.iter().collect()),
            doc.children.iter().collect(),
        )
    }
}

impl<'a> From<&'a SharedDoc> for DocumentNodes<'a> {
    fn from(doc: &'a SharedDoc) -> Self {
        let skeleton = doc.skeleton().clone();
        let pages = skeleton.pages.as_ref().map_or(0, Vec::len);
        Self::new(
            skeleton,
            (0..pages).map(|page| {
                let nodes = doc.page_children(page).unwrap_or_default();
                nodes.iter().map(AsRef::as_ref).collect()
            }),
            doc.root_children().iter().map(AsRef::as_ref).collect(),
        )
    }
}
