//! The one page root a layout read needs. An agent mostly looks at one board
//! of a page (`snapshot_layout` with `parentId`), and page roots share no
//! layout, so that board alone answers it.

use std::collections::HashSet;

use de_editor_core::pen_node_ext::PenNodeExt;
use jian_ops_schema::node::PenNode;

/// The root that alone decides the layout of `parent_id`'s subtree, or
/// `None` when the whole page has to be laid out: no root holds an authored
/// node of that id (it may be inside an instance), or an id in the root is
/// also used by another one. Boxes are looked up by id across the page, so
/// such a root's boxes can depend on the other's.
pub(crate) fn root_deciding_layout_of<'a>(
    roots: &'a [PenNode],
    parent_id: &str,
) -> Option<&'a PenNode> {
    let (at, root) = roots
        .iter()
        .enumerate()
        .find(|(_, root)| any_id(root, &mut |id| id == parent_id))?;
    let mut own = HashSet::new();
    any_id(root, &mut |id| {
        own.insert(instance_part(id));
        false
    });
    let shared = roots.iter().enumerate().any(|(other, root)| {
        other != at && any_id(root, &mut |id| own.contains(instance_part(id)))
    });
    (!shared).then_some(root)
}

/// An instance's content gets `instance__child` ids on the canvas, and a
/// file may hold such an id as authored: compare what stands before it.
fn instance_part(id: &str) -> &str {
    id.split_once("__").map_or(id, |(instance, _)| instance)
}

/// Whether `test` holds for the id of `node` or of one below it.
fn any_id<'a>(node: &'a PenNode, test: &mut impl FnMut(&'a str) -> bool) -> bool {
    test(node.id_str())
        || node
            .children()
            .into_iter()
            .flatten()
            .any(|child| any_id(child, test))
}
