//! Skip the layout-scene rebuild when its inputs are unchanged.
//!
//! [`editor_state_to_active_page_layout_scene`](crate::editor_state_to_active_page_layout_scene)
//! is a pure function of just the document, the authored-geometry latch, the
//! active page index, and the resolved variable table (which folds the active
//! theme and the transient fill / stroke ref caches). It drops every other piece
//! of editor state — selection, hover, chat, viewport, history. Yet the host
//! marks the scene dirty on nearly every interaction: hover (each mouse-move),
//! scroll / zoom, selection / marquee, caret + uncommitted-text drafts (each
//! keystroke), UI toggles, and streamed chat / codegen deltas.
//!
//! This cache holds compact identities for those inputs and skips the rebuild
//! when they still match. Document identity is the editor's
//! `(document_generation, document_revision)` pair, so a UI-only refresh is
//! `O(variables)` rather than cloning and comparing the entire node tree.
//!
//! When the document did change, the page is rebuilt board by board: page
//! roots are laid out one by one, so a root that is deep-equal to the one
//! the scene was built from keeps its scene nodes. An edit then costs its
//! own board, not the page (a 14k-node page takes over half a second to
//! lay out). A root's scene nodes depend on the authored root, on the
//! components its instances looked up (compared too; a changed one rebuilds
//! every root with an instance), and on the inputs that force a whole
//! rebuild: variables, themes, fonts, page, layout mode.

use de_editor_core::pen_node_ext::PenNodeExt;
use de_editor_core::ref_resolve::{first_nodes, root_has_refs, RefExpander};
use de_editor_core::scene_vars::VariableTable;
use de_editor_core::workers::on_workers;
use de_editor_core::{share_nodes, EditorState};
use jian_ops_schema::node::PenNode;
use jian_scene::layout_scene::{LayoutScene, SceneNode};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;

use crate::editor_scene::{page_shell, resolve_tokens, PageShell};

/// The inputs of the last layout-scene build, retained so an unchanged refresh
/// can skip the (taffy + reshape) rebuild.
#[derive(Default)]
pub struct SceneBuildCache {
    last: Option<BuiltInputs>,
    /// What the scene of the active page was built from; empty when that was
    /// not kept.
    page: KeptPage,
    /// Top-level scene nodes that were patched in place since.
    patched: Vec<usize>,
    /// Set by [`Self::recheck`]: compare the document again even though its
    /// revision did not move.
    recheck: bool,
    /// Ids of the roots the last rebuild kept. An address cannot tell: a
    /// rebuilt root may be allocated where the dropped one was.
    #[cfg(test)]
    kept_ids: Vec<String>,
    /// Hashes the node ids in [`BuiltRoot::ids`].
    hasher: RandomState,
}

/// One page's roots as last built.
#[derive(Default)]
struct KeptPage {
    /// The authored roots, shared with the undo history wherever equal.
    roots: Vec<Arc<PenNode>>,
    /// What building each of `roots` gave.
    built: Vec<BuiltRoot>,
    /// Every component the roots' instances looked up, and the node it was.
    components: Vec<(String, Option<Arc<PenNode>>)>,
}

struct BuiltRoot {
    has_refs: bool,
    /// Its top-level scene nodes: one, or none for an instance without a
    /// component.
    scene_nodes: usize,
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
struct BuiltInputs {
    document_generation: u64,
    document_revision: u64,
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
    /// Whether everything but the document's content is the same.
    fn same_context(&self, other: &Self) -> bool {
        self.document_generation == other.document_generation
            && self.preserve_authored_geometry == other.preserve_authored_geometry
            && self.active_page_index == other.active_page_index
            && self.font_generation == other.font_generation
            && self.var_table == other.var_table
            && self.variables == other.variables
            && self.themes == other.themes
    }
}

impl SceneBuildCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bring `scene` up to date with `state`; `false` when it already was.
    ///
    /// `scene` must be the scene the previous call left, changed only
    /// through patches reported with [`Self::scene_patched`].
    pub fn refresh(&mut self, state: &EditorState, scene: &mut LayoutScene) -> bool {
        let inputs = BuiltInputs {
            document_generation: state.document_generation(),
            document_revision: state.document_revision(),
            preserve_authored_geometry: state.editor_ui.preserve_authored_geometry,
            active_page_index: state.ui.active_page_index,
            // Resolves the active theme + transient fill/stroke ref caches +
            // the doc-defined variables — every non-doc input the builder
            // consumes. Proportional to variable count, not node count, so
            // cheap to rebuild per refresh purely for the comparison.
            var_table: crate::editor_state_var_table(state),
            variables: state.doc.variables.clone(),
            themes: state.doc.themes.clone(),
            font_generation: crate::current_font_generation(),
        };
        let same_context = self
            .last
            .as_ref()
            .is_some_and(|last| last.same_context(&inputs));
        let same_revision = self
            .last
            .as_ref()
            .is_some_and(|last| last.document_revision == inputs.document_revision);
        if same_context && same_revision && !self.recheck {
            return false;
        }
        if !same_context {
            self.forget_roots();
        }
        self.recheck = false;
        self.rebuild(state, scene, &inputs, same_context);
        self.last = Some(inputs);
        true
    }

    /// `edited`: the page is the one last built, so its nodes changed.
    fn rebuild(
        &mut self,
        state: &EditorState,
        scene: &mut LayoutScene,
        inputs: &BuiltInputs,
        edited: bool,
    ) {
        let mut page = std::mem::take(&mut self.page);
        let patched = std::mem::take(&mut self.patched);
        #[cfg(test)]
        self.kept_ids.clear();
        let Some(PageShell {
            scene: mut next,
            roots: authored,
            ..
        }) = page_shell(state, None)
        else {
            *scene = LayoutScene::default();
            return;
        };
        let active = next.active_page_index;
        // The first build of a page remembers its roots only where the undo
        // history already holds them: a page someone just looks at then
        // costs no copy of its nodes. Some edits record no undo step (an
        // agent's property writes); the page being edited is remembered then
        // too, or every one of them would lay out the whole page.
        let known = if page.roots.is_empty() {
            history_roots(state, active).or(edited.then_some(&[]))
        } else {
            Some(page.roots.as_slice())
        };
        // At revision 0 instances expand from the component registry.
        let Some(known) = known.filter(|_| state.document_revision() != 0) else {
            *scene = crate::editor_state_to_active_page_layout_scene(state);
            return;
        };
        let roots = share_nodes(authored, known);
        let components_same = components_unchanged(&page.components, state);
        let mut old = OldRoots::new(&mut page, &patched, scene);
        let kept: Vec<Option<(BuiltRoot, Vec<SceneNode>)>> = roots
            .iter()
            .map(|root| {
                old.take(root)
                    .filter(|(built, _)| components_same || !built.has_refs)
            })
            .collect();

        let expander = RefExpander::new(
            roots
                .iter()
                .zip(&kept)
                .filter(|(_, kept)| kept.is_none())
                .map(|(root, _)| root.as_ref()),
            &state.doc,
        );
        #[cfg(test)]
        self.kept_ids.extend(
            roots
                .iter()
                .zip(&kept)
                .filter(|(_, kept)| kept.is_some())
                .map(|(root, _)| root.id_str().to_owned()),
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
        let hasher = &self.hasher;
        let done = on_workers(missing >= PARALLEL_BOARDS, work, |work| match work {
            RootWork::Kept(kept) => kept,
            RootWork::Expanded(nodes) => build_root(Cow::Owned(nodes), true, state, inputs, hasher),
            RootWork::Plain(root) => build_root(
                Cow::Borrowed(std::slice::from_ref(root.as_ref())),
                false,
                state,
                inputs,
                hasher,
            ),
        });
        let mut built = Vec::with_capacity(roots.len());
        let mut children = Vec::with_capacity(roots.len());
        for (facts, nodes) in done {
            built.push(facts);
            children.extend(nodes);
        }
        if has_id_on_two_roots(&built) {
            // Boxes are looked up by id across the page, so a repeated id
            // makes one root's scene depend on another's.
            #[cfg(test)]
            self.kept_ids.clear();
            *scene = crate::editor_state_to_active_page_layout_scene(state);
            return;
        }
        let mut components = page.components;
        if !components_same {
            components.clear();
        }
        for (id, node) in expander.looked_up() {
            if !components.iter().any(|(known, _)| *known == id) {
                components.push((id, node.cloned().map(Arc::new)));
            }
        }
        self.page = KeptPage {
            roots,
            built,
            components,
        };
        next.pages[active].children = children;
        *scene = next;
    }

    fn forget_roots(&mut self) {
        self.page = KeptPage::default();
        self.patched = Vec::new();
    }

    /// Rebuild the roots that changed on the next [`Self::refresh`], even
    /// when the document's revision stays: a live gesture mutates the tree
    /// after its history step already advanced the revision.
    pub fn recheck(&mut self) {
        self.recheck = true;
    }

    /// The caller changed nodes `ids` in `scene` directly. The roots that
    /// hold them are rebuilt on the next [`Self::refresh`] instead of kept.
    pub fn scene_patched(&mut self, scene: &LayoutScene, ids: &[&str]) {
        self.recheck = true;
        let children = scene
            .active_page()
            .map(|page| page.children.as_slice())
            .unwrap_or_default();
        if self.page.scene_nodes() != children.len() {
            self.forget_roots();
            return;
        }
        for (slot, root) in children.iter().enumerate() {
            if !self.patched.contains(&slot) && holds_any(root, ids) {
                self.patched.push(slot);
            }
        }
    }

    /// The kept roots' node count, for the memory report. Nodes the undo
    /// history shares are counted here too.
    pub fn kept_nodes(&self) -> usize {
        fn count(node: &PenNode) -> usize {
            1 + node
                .children()
                .into_iter()
                .flatten()
                .map(count)
                .sum::<usize>()
        }
        let components = self.page.components.iter().filter_map(|(_, c)| c.as_ref());
        let kept = self.page.roots.iter().chain(components);
        kept.map(|root| count(root)).sum()
    }

    /// Forget the cached inputs so the next [`refresh`](Self::refresh)
    /// rebuilds the whole page. Call when the host installs a scene through a
    /// path that bypasses this cache. Whole-state replacement paths must also
    /// call this: a fresh state may restart at the same generation/revision
    /// pair as the document it replaced even though its contents differ.
    pub fn invalidate(&mut self) {
        *self = Self::default();
    }
}

impl KeptPage {
    fn scene_nodes(&self) -> usize {
        self.built.iter().map(|root| root.scene_nodes).sum()
    }
}

/// From this many boards on, laying them out outweighs starting threads.
const PARALLEL_BOARDS: usize = 8;

/// What is left to do for one page root.
enum RootWork<'a> {
    /// Its scene nodes from the last build.
    Kept((BuiltRoot, Vec<SceneNode>)),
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
fn has_id_on_two_roots(roots: &[BuiltRoot]) -> bool {
    let mut seen = HashMap::with_capacity(roots.iter().map(|root| root.ids.len()).sum());
    roots.iter().enumerate().any(|(slot, root)| {
        root.ids
            .iter()
            .any(|id| *seen.entry(*id).or_insert(slot) != slot)
    })
}

/// Whether every component in `components` is still the same node.
fn components_unchanged(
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
fn history_roots(state: &EditorState, page: usize) -> Option<&[Arc<PenNode>]> {
    let step = state.history.past.back().or(state.history.future.back())?;
    if state.doc.pages.is_some() {
        step.doc.page_children(page)
    } else {
        Some(step.doc.root_children())
    }
}

/// The previous build's roots, each until taken.
struct OldRoots {
    /// By the address of the authored root, which the kept page holds on to.
    by_root: HashMap<*const PenNode, (BuiltRoot, Vec<SceneNode>)>,
}

impl OldRoots {
    /// Takes the active page's nodes out of `scene`; `patched` ones are
    /// dropped.
    fn new(page: &mut KeptPage, patched: &[usize], scene: &mut LayoutScene) -> Self {
        let nodes = scene
            .pages
            .get_mut(scene.active_page_index)
            .map(|page| std::mem::take(&mut page.children))
            .unwrap_or_default();
        let mut by_root = HashMap::new();
        if page.scene_nodes() == nodes.len() {
            let mut nodes = nodes.into_iter().enumerate();
            for (root, built) in page.roots.iter().zip(std::mem::take(&mut page.built)) {
                let own: Vec<_> = nodes.by_ref().take(built.scene_nodes).collect();
                if own.iter().all(|(slot, _)| !patched.contains(slot)) {
                    let own = own.into_iter().map(|(_, node)| node).collect();
                    by_root.insert(Arc::as_ptr(root), (built, own));
                }
            }
        }
        Self { by_root }
    }

    /// What was built from exactly `root`, once.
    fn take(&mut self, root: &Arc<PenNode>) -> Option<(BuiltRoot, Vec<SceneNode>)> {
        self.by_root.remove(&Arc::as_ptr(root))
    }
}

/// Whether `node` or a descendant carries one of `ids`.
fn holds_any(node: &SceneNode, ids: &[&str]) -> bool {
    ids.contains(&node.id.as_str()) || node.children.iter().any(|child| holds_any(child, ids))
}

#[cfg(test)]
mod tests {
    use super::*;
    use de_editor_core::EditorState;

    fn state_with_rect(x: f64) -> EditorState {
        let doc = jian_ops_schema::load_str(&format!(
            r#"{{"version":"1.0.0","children":[
              {{"type":"rectangle","id":"r","name":"r","x":{x},"y":0,"width":40,"height":20}}
            ]}}"#
        ))
        .expect("fixture parses")
        .value;
        EditorState::from_document(doc)
    }

    #[test]
    fn first_build_returns_a_scene_then_unchanged_refreshes_are_skipped() {
        let mut cache = SceneBuildCache::new();
        let mut scene = LayoutScene::default();
        let state = state_with_rect(0.0);

        assert!(
            cache.refresh(&state, &mut scene),
            "first build must produce a scene"
        );
        assert!(
            !cache.refresh(&state, &mut scene),
            "an identical refresh must skip the rebuild"
        );
        assert!(
            !cache.refresh(&state, &mut scene),
            "still skipped on repeat"
        );
    }

    #[test]
    fn a_document_change_forces_a_rebuild() {
        let mut cache = SceneBuildCache::new();
        let mut scene = LayoutScene::default();
        let a = state_with_rect(0.0);
        let mut b = state_with_rect(100.0); // node moved → different doc
        b.mark_document_changed();

        assert!(cache.refresh(&a, &mut scene));
        assert!(!cache.refresh(&a, &mut scene));
        assert!(
            cache.refresh(&b, &mut scene),
            "a moved node must rebuild the scene"
        );
        assert!(!cache.refresh(&b, &mut scene));
    }

    #[test]
    fn active_page_and_theme_changes_force_a_rebuild() {
        let mut cache = SceneBuildCache::new();
        let mut scene = LayoutScene::default();
        let mut state = state_with_rect(0.0);
        assert!(cache.refresh(&state, &mut scene));
        assert!(!cache.refresh(&state, &mut scene));

        state.ui.active_page_index = state.ui.active_page_index.wrapping_add(1);
        assert!(
            cache.refresh(&state, &mut scene),
            "an active-page switch must rebuild"
        );

        state.ui.active_page_index = state.ui.active_page_index.wrapping_sub(1);
        let _ = cache.refresh(&state, &mut scene);
        state
            .ui
            .variables
            .active_theme
            .insert("mode".to_string(), "dark".to_string());
        assert!(
            cache.refresh(&state, &mut scene),
            "an active-theme change must rebuild (it re-resolves token fills)"
        );
    }

    #[test]
    fn toggling_preserve_authored_geometry_forces_a_rebuild() {
        // Preview mode flips `preserve_authored_geometry`, which switches the
        // layout-resolution path — so it must rebuild even though the document,
        // theme, and page are unchanged.
        let mut cache = SceneBuildCache::new();
        let mut scene = LayoutScene::default();
        let mut state = state_with_rect(0.0);
        assert!(cache.refresh(&state, &mut scene));
        assert!(!cache.refresh(&state, &mut scene));

        state.editor_ui.preserve_authored_geometry = !state.editor_ui.preserve_authored_geometry;
        assert!(
            cache.refresh(&state, &mut scene),
            "toggling preserve_authored_geometry must rebuild the scene"
        );
    }

    #[test]
    fn invalidate_forces_the_next_build() {
        let mut cache = SceneBuildCache::new();
        let mut scene = LayoutScene::default();
        let state = state_with_rect(0.0);
        assert!(cache.refresh(&state, &mut scene));
        assert!(!cache.refresh(&state, &mut scene));
        cache.invalidate();
        assert!(
            cache.refresh(&state, &mut scene),
            "invalidate must force the next rebuild"
        );
    }
}

#[cfg(test)]
#[path = "scene_cache_incremental_tests.rs"]
mod incremental_tests;
