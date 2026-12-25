//! How deep instances go once they are expanded (#511).
//!
//! An instance takes one authored level and shows its component's, whose
//! own instances show more. The expansion itself stops at the limit
//! (`ref_resolve::cut`), so a document can never overflow the stack; what
//! is measured here tells an edit that it would hide content that way, and
//! finds the instances it already happened to.
//!
//! Components form a graph (each names the ones its instances show), so a
//! depth is a longest path in it, found without recursion: a chain of
//! components can be longer than any stack.
//!
//! Cost: nothing is measured for an edit that brings no instance. One that
//! does looks up the components it names by their registered place, and
//! walks the document once more only when it lands inside a component
//! ([`super::uses`]; many edits in a row share that walk).

use std::collections::{HashMap, HashSet};

use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;
use serde_json::Value;

use super::uses::{each_instance, fits_where_shown, KeptUses};
use super::{locate, MAX_NODE_DEPTH};
use crate::components::ComponentLibrary;
use crate::instance_descendants::PATH_SEPARATOR;
use crate::node_id::NodeId;
use crate::pen_node_ext::PenNodeExt;
use crate::ref_resolve::first_nodes;

/// A node of the graph: its own depth, and what following each edge adds.
#[derive(Default)]
pub(super) struct Step<'a> {
    pub(super) own: usize,
    pub(super) next: Vec<(&'a str, usize)>,
}

/// Longest paths through a graph, each found once. A node on a cycle counts
/// the path up to where it closes, as the expansion drops it there.
#[derive(Default)]
pub(super) struct LongestPaths<'a> {
    known: HashMap<&'a str, usize>,
}

impl<'a> LongestPaths<'a> {
    pub(super) fn from(
        &mut self,
        start: &'a str,
        mut step: impl FnMut(&'a str) -> Step<'a>,
    ) -> usize {
        let mut open: Vec<(&'a str, Step<'a>, usize)> = Vec::new();
        let mut on_path = HashSet::new();
        let mut enter = Some(start);
        loop {
            if let Some(id) = enter.take() {
                if !self.known.contains_key(id) && on_path.insert(id) {
                    open.push((id, step(id), 0));
                }
            }
            let Some((id, step, at)) = open.last_mut() else {
                break;
            };
            if let Some((next, _)) = step.next.get(*at) {
                *at += 1;
                enter = Some(next);
                continue;
            }
            let through = step
                .next
                .iter()
                .filter_map(|(next, add)| Some(self.known.get(next)? + add));
            let longest = through.fold(step.own, usize::max);
            self.known.insert(id, longest);
            on_path.remove(id);
            open.pop();
        }
        self.known.get(start).copied().unwrap_or(0)
    }
}

/// Measures expanded heights against one document.
struct Shown<'a> {
    doc: &'a PenDocument,
    components: Option<&'a ComponentLibrary>,
    /// The node each `ref` target names.
    targets: HashMap<&'a str, Option<&'a PenNode>>,
    /// The masters met so far, by their own id.
    masters: HashMap<&'a str, &'a PenNode>,
    heights: LongestPaths<'a>,
    /// Where `descendants` keys lead, by master and key.
    places: HashMap<(&'a str, &'a str), Option<KeyPlace<'a>>>,
}

/// Where a `descendants` key leads: the level below the instance's own place
/// (1 is the instance itself), and the master shown there if that node is an
/// instance.
type KeyPlace<'a> = (usize, Option<&'a str>);

impl<'a> Shown<'a> {
    fn new(doc: &'a PenDocument, components: Option<&'a ComponentLibrary>) -> Self {
        Self {
            doc,
            components,
            targets: HashMap::new(),
            masters: HashMap::new(),
            heights: LongestPaths::default(),
            places: HashMap::new(),
        }
    }

    /// What `target` names, as the canvas looks it up.
    fn target(&mut self, target: &'a str) -> Option<&'a PenNode> {
        let (doc, components) = (self.doc, self.components);
        *self.targets.entry(target).or_insert_with(|| {
            components
                .and_then(|library| library.root_near_stored_location(doc, &NodeId::new(target)))
                .or_else(|| first_nodes(doc, &HashSet::from([target])).remove(target))
        })
    }

    /// The id of the master shown for `target`, remembered in `masters`.
    fn master(&mut self, target: &'a str, instance: Option<&'a PenNode>) -> Option<&'a str> {
        let mut node = self.target(target)?;
        if let Some(PenNode::Ref(reference)) = instance {
            node = crate::component_set::shown_variant(node, reference)?;
        }
        self.masters.entry(node.id_str()).or_insert(node);
        Some(node.id_str())
    }

    /// The authored height of `nodes` and the masters their instances show,
    /// each with the levels above it.
    fn step(&mut self, nodes: &'a [PenNode]) -> Step<'a> {
        let mut out = Step::default();
        let mut open: Vec<(&'a PenNode, usize)> = nodes.iter().map(|node| (node, 1)).collect();
        while let Some((node, level)) = open.pop() {
            out.own = out.own.max(level);
            if let PenNode::Ref(reference) = node {
                let shown = self.master(&reference.target, Some(node));
                out.next.extend(shown.map(|id| (id, level - 1)));
                let entries = reference.descendants.iter().flatten();
                let entries = entries.map(|(key, entry)| (key.as_str(), entry));
                self.owned(entries.collect(), shown, level - 1, &mut out);
            }
            let children = node.children().into_iter().flatten();
            open.extend(children.map(|child| (child, level + 1)));
        }
        out
    }

    /// Count what an instance of `master`, `above` levels below the start,
    /// owns in its `descendants`. It is drawn where its key leads, which may
    /// be far down the master (a slot's frame, #376).
    fn owned(
        &mut self,
        entries: Vec<(&'a str, &'a Value)>,
        master: Option<&'a str>,
        above: usize,
        out: &mut Step<'a>,
    ) {
        let mut open = vec![(entries, master, above)];
        while let Some((entries, master, above)) = open.pop() {
            for (key, entry) in entries.iter().filter(|(_, entry)| brings_nodes(entry)) {
                let (key, entry) = (*key, *entry);
                // A key that leads nowhere counts as a child of the master.
                let place = master.and_then(|master| self.key_place(master, &entries, key));
                let (at, inside) = place.unwrap_or((2, None));
                let mut nodes = vec![(entry, above + at, inside)];
                while let Some((node, level, mut shown)) = nodes.pop() {
                    out.own = out.own.max(level);
                    if let Some(target) = owned_target(node) {
                        shown = self.master(target, None);
                        out.next.extend(shown.map(|id| (id, level - 1)));
                    }
                    if let Some(own) = node.get("descendants").and_then(Value::as_object) {
                        let own = own.iter().map(|(key, entry)| (key.as_str(), entry));
                        open.push((own.collect(), shown, level - 1));
                    }
                    let children = node.get("children").and_then(Value::as_array);
                    nodes.extend(children.into_iter().flatten().map(|n| (n, level + 1, None)));
                }
            }
        }
    }

    /// Where `key`, one of `entries` on an instance of `master`, leads.
    fn key_place(
        &mut self,
        master: &'a str,
        entries: &[(&'a str, &'a Value)],
        key: &'a str,
    ) -> Option<KeyPlace<'a>> {
        if let Some(place) = self.places.get(&(master, key)) {
            return *place;
        }
        let place = self.find_key(master, key);
        self.places.insert((master, key), place);
        // Else the key goes through content the instance itself brought.
        place.or_else(|| self.key_in_content(master, entries, key))
    }

    /// [`Self::key_place`] through the masters alone.
    fn find_key(&mut self, master: &'a str, key: &'a str) -> Option<KeyPlace<'a>> {
        let mut place = (1, Some(master));
        for segment in key.split(PATH_SEPARATOR) {
            // An instance is drawn as its master, on the same level.
            let (above, root) = (place.0 - 1, self.masters.get(place.1?).copied()?);
            let id = NodeId::new_opt(segment)?;
            let (node, level) = locate(std::slice::from_ref(root), &id)?;
            let shown = match node {
                PenNode::Ref(reference) => self.master(&reference.target, Some(node)),
                _ => None,
            };
            place = (above + level, shown);
        }
        Some(place)
    }

    /// [`Self::key_place`] for `…/content/…/node`, where another entry of
    /// the instance holds `content`.
    fn key_in_content(
        &mut self,
        master: &'a str,
        entries: &[(&'a str, &'a Value)],
        key: &'a str,
    ) -> Option<KeyPlace<'a>> {
        // Content stands beside its frame, so the paths differ in the last
        // part; the longest path with an owner is the innermost content.
        let ends = key.match_indices(PATH_SEPARATOR).map(|(at, _)| at);
        for end in ends.collect::<Vec<_>>().into_iter().rev() {
            let (path, rest) = (&key[..end], &key[end + 1..]);
            let (prefix, id) = path.rsplit_once(PATH_SEPARATOR).unwrap_or(("", path));
            let owner = entries.iter().find_map(|(frame, entry)| {
                let beside = frame.rsplit_once(PATH_SEPARATOR).map_or("", |(at, _)| at);
                if beside != prefix || frame.len() >= key.len() {
                    return None;
                }
                Some((*frame, find_owned(entry, id)?))
            });
            if let Some((frame, (content, below))) = owner {
                // Shorter than `key`, so this ends.
                let (at, _) = self.key_place(master, entries, frame)?;
                let shown = self.master(owned_target(content)?, None)?;
                let (level, shown) = self.key_place(shown, entries, rest)?;
                return Some((at + below + level - 1, shown));
            }
        }
        None
    }

    /// Levels the master `id` takes with its instances expanded.
    fn height(&mut self, id: &'a str) -> usize {
        let mut heights = std::mem::take(&mut self.heights);
        let height = heights.from(id, |id| match self.masters.get(id).copied() {
            // The expansion leaves a component that is an instance itself.
            Some(PenNode::Ref(_)) | None => Step {
                own: 1,
                next: Vec::new(),
            },
            Some(master) => self.step(std::slice::from_ref(master)),
        });
        self.heights = heights;
        height
    }

    /// Levels `nodes` take with their instances expanded.
    fn forest_height(&mut self, nodes: &'a [PenNode]) -> usize {
        let Step { own, next } = self.step(nodes);
        next.into_iter()
            .map(|(id, above)| above + self.height(id))
            .fold(own, usize::max)
    }
}

/// Whether a `descendants` entry is or holds nodes, and is no bare override.
fn brings_nodes(entry: &Value) -> bool {
    ["children", "descendants", "type"]
        .iter()
        .any(|key| entry.get(key).is_some_and(|value| !value.is_null()))
}

/// What an owned node names, when it is an instance.
fn owned_target(node: &Value) -> Option<&str> {
    (node.get("type")?.as_str()? == "ref").then_some(())?;
    node.get("ref")?.as_str()
}

/// The owned node `id` below `entry` and how many levels below.
fn find_owned<'v>(entry: &'v Value, id: &str) -> Option<(&'v Value, usize)> {
    let mut open = vec![(entry, 0)];
    while let Some((node, below)) = open.pop() {
        if below > 0 && node.get("id").and_then(Value::as_str) == Some(id) {
            return Some((node, below));
        }
        let children = node.get("children").and_then(Value::as_array);
        open.extend(children.into_iter().flatten().map(|n| (n, below + 1)));
    }
    None
}

/// An authored instance: what it names, its level, and the components
/// around it.
struct Placed<'a> {
    node: &'a PenNode,
    target: &'a str,
    level: usize,
    inside: Vec<&'a str>,
}

/// Every instance in the page trees of `doc`.
fn placed_instances(doc: &PenDocument) -> Vec<Placed<'_>> {
    let mut out = Vec::new();
    let pages = doc.pages.iter().flatten().map(|page| &page.children);
    for roots in pages.chain([&doc.children]) {
        each_instance(&[], roots, |node, target, level, masters| {
            out.push(Placed {
                node,
                target,
                level,
                inside: masters.iter().map(|(id, _)| *id).collect(),
            });
        });
    }
    out
}

/// Whether `nodes`, placed below `around`, are drawn whole. Nodes without an
/// instance always pass: the authored limit covers them.
pub(super) fn fits_expanded(
    doc: &PenDocument,
    components: &ComponentLibrary,
    kept: Option<&KeptUses>,
    around: &[&PenNode],
    nodes: &[PenNode],
) -> bool {
    let mut open: Vec<&PenNode> = nodes.iter().collect();
    let mut holds_instance = false;
    while let (false, Some(node)) = (holds_instance, open.pop()) {
        holds_instance = matches!(node, PenNode::Ref(_));
        open.extend(node.children().into_iter().flatten());
    }
    !holds_instance
        || fits_where_shown(
            doc,
            kept,
            around,
            Shown::new(doc, Some(components)).forest_height(nodes),
        )
}

/// [`fits_expanded`] for one plain instance of `component`.
pub(crate) fn component_fits(
    doc: &PenDocument,
    components: &ComponentLibrary,
    around: &[&PenNode],
    component: &str,
) -> bool {
    let mut shown = Shown::new(doc, Some(components));
    let height = match shown.master(component, None) {
        Some(id) => shown.height(id),
        None => 1,
    };
    fits_where_shown(doc, None, around, height)
}

/// The instances among `placed`, all of `doc`, that are not drawn whole.
fn cut_among<'p, 'a>(doc: &'a PenDocument, placed: &'p [Placed<'a>]) -> Vec<&'p Placed<'a>> {
    let mut shown = Shown::new(doc, None);
    // Every target at once: looking each up alone walks the document.
    let targets: HashSet<&str> = placed.iter().map(|instance| instance.target).collect();
    let found = first_nodes(doc, &targets);
    let named = targets.iter().map(|id| (*id, found.get(id).copied()));
    shown.targets.extend(named);
    placed
        .iter()
        .filter(|instance| {
            let height = shown.forest_height(std::slice::from_ref(instance.node));
            instance.level - 1 + height > MAX_NODE_DEPTH
        })
        .collect()
}

/// The instances of `doc` that are not drawn whole because their content
/// passes the nesting limit, by id in document order. Of a chain of them
/// only the innermost, where a level has to go. One walk of the document,
/// for opening and linting it.
pub fn cut_instances(doc: &PenDocument) -> Vec<String> {
    let placed = placed_instances(doc);
    let cut = cut_among(doc, &placed);
    let outer: HashSet<&str> = cut
        .iter()
        .flat_map(|instance| instance.inside.iter().copied())
        .collect();
    cut.iter()
        .filter(|instance| !outer.contains(instance.target))
        .map(|instance| instance.node.id_str().to_owned())
        .collect()
}

/// Whether `after` cuts an instance that `before` showed whole (or did not
/// have). For a write that changes what instances anywhere show, like one to
/// a component set: a walk of the document, and of the old one only when
/// there is something to compare.
pub(crate) fn cuts_more(after: &PenDocument, before: impl FnOnce() -> PenDocument) -> bool {
    let placed = placed_instances(after);
    let cut = cut_among(after, &placed);
    if cut.is_empty() {
        return false;
    }
    let before = before();
    let placed_before = placed_instances(&before);
    let cut_before = cut_among(&before, &placed_before);
    let known: HashSet<&str> = cut_before.iter().map(|cut| cut.node.id_str()).collect();
    cut.iter().any(|cut| !known.contains(cut.node.id_str()))
}
