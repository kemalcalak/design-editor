//! Building the scene nodes of a page root by root, for the caches that keep
//! the roots an edit did not reach ([`crate::scene_cache`],
//! [`crate::root_bounds`]).

use de_editor_core::pen_node_ext::PenNodeExt;
use de_editor_core::ref_resolve::{first_nodes, root_has_refs, RefExpander};
use de_editor_core::scene_vars::VariableTable;
use de_editor_core::workers::on_workers;
use de_editor_core::EditorState;
use jian_ops_schema::node::PenNode;
use jian_scene::layout_scene::SceneNode;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;

use crate::editor_scene::resolve_tokens;

/// Every component the roots' instances looked up, and the node it was.
pub(crate) type Components = Vec<(String, Option<Arc<PenNode>>)>;

pub(crate) struct BuiltRoot {
    pub(crate) has_refs: bool,
    /// Its top-level scene nodes: one, or none for an instance without a
    /// component.
    pub(crate) scene_nodes: usize,
    /// Hash of every node id it holds once expanded.
    ids: Vec<u64>,
}

/// Every value `editor_state_to_active_page_layout_scene` reads off the
/// `EditorState`:
/// the document, the authored-geometry latch (preview toggles it, changing the
/// layout mode), the active page index, and the resolved variable table — which
/// folds the active theme plus the transient fill / stroke ref caches, i.e. all
/// the non-doc resolution inputs. Everything else on the state (selection /
/// chat / hover / viewport) is dropped by the builder.
pub(crate) struct BuiltInputs {
    document_generation: u64,
    pub(crate) document_revision: u64,
    preserve_authored_geometry: bool,
    active_page_index: usize,
    var_table: VariableTable,
    /// The definitions the tokens inside a root resolve against.
    variables: Option<BTreeMap<String, jian_ops_schema::variable::VariableDefinition>>,
    themes: Option<BTreeMap<String, Vec<String>>>,
    /// Font-registry generation the scene was laid out against. A runtime
    /// font import/removal advances it without touching the document, so it
    /// must gate the rebuild — otherwise an already-open document keeps its
    /// stale (fallback-font) layout after an import.
    font_generation: u64,
}

impl BuiltInputs {
    pub(crate) fn of(state: &EditorState, page_index: usize) -> Self {
        Self {
            document_generation: state.document_generation(),
            document_revision: state.document_revision(),
            preserve_authored_geometry: state.editor_ui.preserve_authored_geometry,
            active_page_index: page_index,
            // Resolves the active theme + transient fill/stroke ref caches +
            // the doc-defined variables — every non-doc input the builder
            // consumes. Proportional to variable count, not node count, so
            // cheap to rebuild per refresh purely for the comparison.
            var_table: crate::editor_state_var_table(state),
            variables: state.doc.variables.clone(),
            themes: state.doc.themes.clone(),
            font_generation: crate::current_font_generation(),
        }
    }

    /// Whether everything but the document's content is the same.
    pub(crate) fn same_context(&self, other: &Self) -> bool {
        self.document_generation == other.document_generation
            && self.preserve_authored_geometry == other.preserve_authored_geometry
            && self.active_page_index == other.active_page_index
            && self.font_generation == other.font_generation
            && self.var_table == other.var_table
            && self.variables == other.variables
            && self.themes == other.themes
    }
}

/// Every root of a page: `kept` where an earlier build still holds, else
/// built and passed through `keep`, plus the components they looked up.
/// `None` when an id is on two roots: boxes are looked up by id across the
/// page, so one root's scene then depends on another's and the page has to
/// be built whole.
pub(crate) fn build_roots<R: Send>(
    state: &EditorState,
    inputs: &BuiltInputs,
    roots: &[Arc<PenNode>],
    kept: Vec<Option<(BuiltRoot, R)>>,
    hasher: &RandomState,
    keep: impl Fn(Vec<SceneNode>) -> R + Sync,
) -> Option<(Vec<(BuiltRoot, R)>, Components)> {
    let expander = RefExpander::new(
        roots
            .iter()
            .zip(&kept)
            .filter(|(_, kept)| kept.is_none())
            .map(|(root, _)| root.as_ref()),
        &state.doc,
    );
    // Every board of a page edited for the first time: worth the threads.
    let missing = kept.iter().filter(|kept| kept.is_none()).count();
    let work: Vec<_> = roots
        .iter()
        .zip(kept)
        .map(|(root, kept)| match kept {
            Some(kept) => RootWork::Kept(kept),
            None if root_has_refs(root) => RootWork::Expanded(expander.expand(root)),
            None => RootWork::Plain(root),
        })
        .collect();
    let build = |nodes, has_refs| {
        let (facts, nodes) = build_root(nodes, has_refs, state, inputs, hasher);
        (facts, keep(nodes))
    };
    let done = on_workers(missing >= PARALLEL_BOARDS, work, |work| match work {
        RootWork::Kept(kept) => kept,
        RootWork::Expanded(nodes) => build(Cow::Owned(nodes), true),
        RootWork::Plain(root) => build(Cow::Borrowed(std::slice::from_ref(root.as_ref())), false),
    });
    if has_id_on_two_roots(done.iter().map(|(facts, _)| facts)) {
        return None;
    }
    let looked_up = expander
        .looked_up()
        .into_iter()
        .map(|(id, node)| (id, node.cloned().map(Arc::new)))
        .collect();
    Some((done, looked_up))
}

/// The components to compare next time: the known ones, while they still
/// hold, and the ones just looked up.
pub(crate) fn keep_components(
    mut known: Components,
    still_hold: bool,
    looked_up: Components,
) -> Components {
    if !still_hold {
        known.clear();
    }
    for (id, node) in looked_up {
        if !known.iter().any(|(known, _)| *known == id) {
            known.push((id, node));
        }
    }
    known
}

/// From this many boards on, laying them out outweighs starting threads.
const PARALLEL_BOARDS: usize = 8;

/// What is left to do for one page root.
enum RootWork<'a, R> {
    /// Its scene nodes from the last build.
    Kept((BuiltRoot, R)),
    /// Build it from its expansion (it holds instances).
    Expanded(Vec<PenNode>),
    /// Build it as authored.
    Plain(&'a Arc<PenNode>),
}

/// One page root's scene nodes, as the whole-page builder makes them.
/// `expanded` is the root with its instances expanded, `has_refs` whether it
/// had any.
fn build_root(
    expanded: Cow<'_, [PenNode]>,
    has_refs: bool,
    state: &EditorState,
    inputs: &BuiltInputs,
    hasher: &RandomState,
) -> (BuiltRoot, Vec<SceneNode>) {
    let prepared = resolve_tokens(state, expanded);
    let payload = crate::adapter::pen_roots_to_page_payload(
        "",
        "",
        prepared.as_ref(),
        inputs.active_page_index,
        inputs.preserve_authored_geometry,
    );
    let nodes: Vec<SceneNode> = payload
        .children
        .iter()
        .map(|node| crate::layout_scene::node_payload_to_scene(node, &inputs.var_table, 1.0))
        .collect();
    let mut ids = Vec::new();
    for node in prepared.iter() {
        hash_ids(node, hasher, &mut ids);
    }
    let facts = BuiltRoot {
        has_refs,
        scene_nodes: nodes.len(),
        ids,
    };
    (facts, nodes)
}

fn hash_ids(node: &PenNode, hasher: &RandomState, out: &mut Vec<u64>) {
    out.push(hasher.hash_one(node.id_str()));
    for child in node.children().into_iter().flatten() {
        hash_ids(child, hasher, out);
    }
}

/// Whether two roots hold a node with the same id. Two ids with one hash
/// read as the same id, which only costs a whole-page build.
fn has_id_on_two_roots<'a>(roots: impl Iterator<Item = &'a BuiltRoot> + Clone) -> bool {
    let mut seen = HashMap::with_capacity(roots.clone().map(|root| root.ids.len()).sum());
    roots.enumerate().any(|(slot, root)| {
        root.ids
            .iter()
            .any(|id| *seen.entry(*id).or_insert(slot) != slot)
    })
}

/// Whether every component in `components` is still the same node.
pub(crate) fn components_unchanged(
    components: &[(String, Option<Arc<PenNode>>)],
    state: &EditorState,
) -> bool {
    let ids: HashSet<&str> = components.iter().map(|(id, _)| id.as_str()).collect();
    let now = first_nodes(&state.doc, &ids);
    components
        .iter()
        .all(|(id, node)| now.get(id.as_str()).copied() == node.as_deref())
}

/// The active page's roots in the undo step next to the live document.
pub(crate) fn history_roots(state: &EditorState, page: usize) -> Option<&[Arc<PenNode>]> {
    let step = state.history.past.back().or(state.history.future.back())?;
    if state.doc.pages.is_some() {
        step.doc.page_children(page)
    } else {
        Some(step.doc.root_children())
    }
}
