//! Where the components of a document are shown (#511).
//!
//! What goes into a component is drawn once per instance of it, however
//! deep that one stands. Telling how deep takes every instance in the
//! document, one walk. A run of writes and a drop of many nodes ask for each
//! node they place, so while [`EditorState::keep_instance_uses`] is on the
//! walk is done once and what is placed or taken away is counted in and out.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;

use super::shown::{LongestPaths, Step};
use super::{path_to, MAX_NODE_DEPTH};
use crate::node_id::NodeId;
use crate::pen_node_ext::PenNodeExt;
use crate::state::EditorState;

pub(super) fn is_master(node: &PenNode) -> bool {
    matches!(node, PenNode::Frame(frame) if frame.reusable == Some(true))
}

/// Visit every instance in `nodes`, which stand below `around` (a path from
/// a page root): the instance, what it names, its level, and the masters
/// around it with their levels.
pub(super) fn each_instance<'a>(
    around: &[&'a PenNode],
    nodes: &'a [PenNode],
    mut visit: impl FnMut(&'a PenNode, &'a str, usize, &[(&'a str, usize)]),
) {
    let mut masters: Vec<(&str, usize)> = Vec::new();
    for (index, node) in around.iter().enumerate() {
        if is_master(node) {
            masters.push((node.id_str(), index + 1));
        }
    }
    let above = around.len();
    let mut open = vec![nodes.iter()];
    while let Some(siblings) = open.last_mut() {
        let Some(node) = siblings.next() else {
            open.pop();
            // The node whose children these were.
            let level = above + open.len();
            if level > above && masters.last().is_some_and(|(_, at)| *at == level) {
                masters.pop();
            }
            continue;
        };
        let level = above + open.len();
        if let PenNode::Ref(reference) = node {
            visit(node, &reference.target, level, &masters);
        }
        if let Some(children) = node.children() {
            if is_master(node) {
                masters.push((node.id_str(), level));
            }
            open.push(children.iter());
        }
    }
}

/// How often something stands at each level; only the deepest matters, the
/// others say what is left when that one goes.
type Levels = BTreeMap<usize, usize>;

/// The instances of one target.
#[derive(Debug, Clone, Default)]
struct Uses {
    levels: Levels,
    /// How far below each master around them they stand.
    inside: HashMap<String, Levels>,
}

/// Every instance in the page trees of a document, by what it names.
#[derive(Debug, Clone, Default)]
pub(crate) struct InstanceUses {
    by_target: HashMap<String, Uses>,
}

impl InstanceUses {
    fn of(doc: &PenDocument) -> Self {
        let mut out = Self::default();
        let pages = doc.pages.iter().flatten().map(|page| &page.children);
        for roots in pages.chain([&doc.children]) {
            out.count(&[], roots, true);
        }
        out
    }

    /// Count the instances in `nodes`, below `around`, in or out.
    fn count(&mut self, around: &[&PenNode], nodes: &[PenNode], add: bool) {
        each_instance(around, nodes, |_, target, level, masters| {
            let uses = entry(&mut self.by_target, target);
            tally(&mut uses.levels, level, add);
            for (id, at) in masters {
                tally(entry(&mut uses.inside, id), level - at, add);
            }
        });
    }

    /// The deepest level an instance of `master` is drawn on; `None` when
    /// there is none.
    fn deepest<'a>(&'a self, paths: &mut LongestPaths<'a>, master: &'a str) -> Option<usize> {
        self.by_target
            .get(master)
            .filter(|uses| !uses.levels.is_empty())?;
        Some(paths.from(master, |id| {
            let mut step = Step::default();
            if let Some(uses) = self.by_target.get(id) {
                step.own = deepest_of(&uses.levels).unwrap_or(0);
                let next = uses.inside.iter();
                step.next = next
                    .filter_map(|(id, levels)| Some((id.as_str(), deepest_of(levels)?)))
                    .collect();
            }
            step
        }))
    }

    /// Whether `height` levels below `around` stay inside the limit wherever
    /// the masters among those are shown. A place that is itself already
    /// below the limit is not counted; nothing in it is drawn anyway.
    fn admit(&self, around: &[&PenNode], height: usize) -> bool {
        let mut paths = LongestPaths::default();
        around.iter().enumerate().all(|(index, node)| {
            if !is_master(node) {
                return true;
            }
            let Some(deepest) = self.deepest(&mut paths, node.id_str()) else {
                return true;
            };
            let parent = deepest + around.len() - (index + 1);
            parent > MAX_NODE_DEPTH || parent + height <= MAX_NODE_DEPTH
        })
    }
}

fn deepest_of(levels: &Levels) -> Option<usize> {
    levels.last_key_value().map(|(level, _)| *level)
}

/// The value of `key`, without a new `String` for one that is there.
fn entry<'m, V: Default>(map: &'m mut HashMap<String, V>, key: &str) -> &'m mut V {
    if !map.contains_key(key) {
        map.insert(key.to_owned(), V::default());
    }
    map.get_mut(key).expect("just inserted")
}

fn tally(levels: &mut Levels, level: usize, add: bool) {
    let count = levels.entry(level).or_default();
    *count = match add {
        true => *count + 1,
        false => count.saturating_sub(1),
    };
    if *count == 0 {
        levels.remove(&level);
    }
}

/// The instances of the document, found when first asked for.
pub(crate) type KeptUses = OnceLock<InstanceUses>;

/// Whether `height` levels placed below the nodes `around` (page root
/// first) stay inside the limit wherever those are shown.
pub(super) fn fits_where_shown(
    doc: &PenDocument,
    kept: Option<&KeptUses>,
    around: &[&PenNode],
    height: usize,
) -> bool {
    if around.len() + height > MAX_NODE_DEPTH {
        return false;
    }
    if !around.iter().any(|node| is_master(node)) {
        return true;
    }
    match kept {
        Some(kept) => kept
            .get_or_init(|| InstanceUses::of(doc))
            .admit(around, height),
        None => InstanceUses::of(doc).admit(around, height),
    }
}

impl EditorState {
    /// Run `writes`, which ask about or place many nodes, with one walk for
    /// all of their nesting checks. Everything in it that adds, moves or
    /// removes a node must say so (`moving_uses`, `note_placed_uses`).
    pub fn keep_instance_uses<T>(&mut self, writes: impl FnOnce(&mut Self) -> T) -> T {
        let outer = self.instance_uses.replace(KeptUses::new());
        let out = writes(self);
        // An outer run did not see these writes.
        self.instance_uses = outer.map(|_| KeptUses::new());
        out
    }

    /// Forget what is kept: a write may have changed where instances stand.
    pub(crate) fn forget_instance_uses(&mut self) {
        if let Some(kept) = self.instance_uses.as_mut() {
            *kept = KeptUses::new();
        }
    }

    /// Count in `nodes`, about to be placed below the node at `path` of the
    /// active page (empty = the page root).
    pub(crate) fn note_placed_uses(&mut self, path: &[usize], nodes: &[PenNode]) {
        if let Some(mut kept) = self.instance_uses.take() {
            if let Some(uses) = kept.get_mut() {
                let around = crate::walkers::nodes_on(self.active_children(), path);
                uses.count(&around, nodes, true);
            }
            self.instance_uses = Some(kept);
        }
    }

    /// Count in the node `id` of the active page, just placed there.
    pub(crate) fn note_new_uses(&mut self, id: &NodeId) {
        self.recount_node(id, true);
    }

    /// Run `write`, which moves the node `id` of the active page and nothing
    /// else, and count its instances where they then stand.
    pub(crate) fn moving_uses<T>(&mut self, id: &NodeId, write: impl FnOnce(&mut Self) -> T) -> T {
        self.recount_node(id, false);
        let out = write(self);
        self.recount_node(id, true);
        out
    }

    fn recount_node(&mut self, id: &NodeId, add: bool) {
        let Some(mut kept) = self.instance_uses.take() else {
            return;
        };
        if let Some(uses) = kept.get_mut() {
            let path = path_to(self.active_children(), id);
            if let Some((node, around)) = path.as_deref().and_then(<[_]>::split_last) {
                uses.count(around, std::slice::from_ref(*node), add);
            }
        }
        self.instance_uses = Some(kept);
    }
}
