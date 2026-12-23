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
//! lay out). Everything a root's scene nodes depend on is either in the
//! compared root (instances expanded, tokens resolved) or in the inputs that
//! force a whole rebuild.

use de_editor_core::pen_node_ext::PenNodeExt;
use de_editor_core::scene_vars::VariableTable;
use de_editor_core::{share_nodes, EditorState};
use jian_ops_schema::node::PenNode;
use jian_scene::layout_scene::{LayoutScene, SceneNode};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use crate::editor_scene::{page_shell, prepare_roots, PageShell};

/// The inputs of the last layout-scene build, retained so an unchanged refresh
/// can skip the (taffy + reshape) rebuild.
#[derive(Default)]
pub struct SceneBuildCache {
    last: Option<BuiltInputs>,
    /// The page roots the scene was built from, in scene order, as the
    /// layout pass took them; empty when they were not kept. The nodes are
    /// shared with the undo history wherever they are equal.
    roots: Vec<Arc<PenNode>>,
    /// Slots of `roots` whose scene nodes were patched in place since.
    patched: Vec<usize>,
    /// Set by [`Self::recheck`]: compare the document again even though its
    /// revision did not move.
    recheck: bool,
    /// Ids of the roots the last rebuild kept. An address cannot tell: a
    /// rebuilt root may be allocated where the dropped one was.
    #[cfg(test)]
    kept_ids: Vec<String>,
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
        self.rebuild(state, scene, &inputs);
        self.last = Some(inputs);
        true
    }

    fn rebuild(&mut self, state: &EditorState, scene: &mut LayoutScene, inputs: &BuiltInputs) {
        let roots = std::mem::take(&mut self.roots);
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
        let prepared = prepare_roots(state, authored);
        if has_id_on_two_roots(&prepared) {
            // Boxes are looked up by id across the page, so a repeated id
            // makes one root's scene depend on another's.
            *scene = crate::editor_state_to_active_page_layout_scene(state);
            return;
        }
        let mut old = BuiltRoots::new(roots, &patched, scene);
        let kept = match prepared {
            Cow::Owned(nodes) => share_owned(nodes, &old.roots),
            Cow::Borrowed(nodes) if !old.roots.is_empty() => share_nodes(nodes, &old.roots),
            // The first build of a page. Remember its roots only where the
            // undo history already holds them: a page someone just looks at
            // then costs no copy of its nodes.
            Cow::Borrowed(nodes) => match history_roots(state, active) {
                Some(history) => share_nodes(nodes, history),
                None => {
                    next.pages[active].children =
                        nodes.iter().map(|root| build_root(root, inputs)).collect();
                    *scene = next;
                    return;
                }
            },
        };
        next.pages[active].children = kept
            .iter()
            .map(|root| {
                let Some(node) = old.take(root) else {
                    return build_root(root, inputs);
                };
                #[cfg(test)]
                self.kept_ids.push(node.id.clone());
                node
            })
            .collect();
        self.roots = kept;
        *scene = next;
    }

    fn forget_roots(&mut self) {
        self.roots = Vec::new();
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
        if self.roots.len() != children.len() {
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
        self.roots.iter().map(|root| count(root)).sum()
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

/// One page root as the whole-page builder turns it into scene nodes.
fn build_root(root: &PenNode, inputs: &BuiltInputs) -> SceneNode {
    let payload = crate::adapter::pen_roots_to_page_payload(
        "",
        "",
        std::slice::from_ref(root),
        inputs.active_page_index,
        inputs.preserve_authored_geometry,
    );
    // One payload per root, always (`build_page`).
    crate::layout_scene::node_payload_to_scene(&payload.children[0], &inputs.var_table, 1.0)
}

/// Whether two of `roots` hold a node with the same id.
fn has_id_on_two_roots(roots: &[PenNode]) -> bool {
    fn clashes<'a>(node: &'a PenNode, root: usize, seen: &mut HashMap<&'a str, usize>) -> bool {
        *seen.entry(node.id_str()).or_insert(root) != root
            || node
                .children()
                .into_iter()
                .flatten()
                .any(|child| clashes(child, root, seen))
    }
    let mut seen = HashMap::new();
    roots
        .iter()
        .enumerate()
        .any(|(root, node)| clashes(node, root, &mut seen))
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

/// [`share_nodes`] for nodes this build owns: a changed one is moved into
/// its `Arc`, not cloned.
fn share_owned(nodes: Vec<PenNode>, prev: &[Arc<PenNode>]) -> Vec<Arc<PenNode>> {
    let by_id: HashMap<&str, &Arc<PenNode>> = prev.iter().map(|a| (a.id_str(), a)).collect();
    nodes
        .into_iter()
        .map(|node| match by_id.get(node.id_str()) {
            Some(prev) if prev.as_ref() == &node => Arc::clone(prev),
            _ => Arc::new(node),
        })
        .collect()
}

/// The previous build: its roots and their scene nodes, each until taken.
struct BuiltRoots {
    roots: Vec<Arc<PenNode>>,
    nodes: Vec<Option<SceneNode>>,
    slots: HashMap<*const PenNode, usize>,
}

impl BuiltRoots {
    fn new(roots: Vec<Arc<PenNode>>, patched: &[usize], scene: &mut LayoutScene) -> Self {
        let nodes = scene
            .pages
            .get_mut(scene.active_page_index)
            .map(|page| std::mem::take(&mut page.children))
            .unwrap_or_default();
        if roots.len() != nodes.len() {
            return Self {
                roots: Vec::new(),
                nodes: Vec::new(),
                slots: HashMap::new(),
            };
        }
        let mut nodes: Vec<Option<SceneNode>> = nodes.into_iter().map(Some).collect();
        for slot in patched {
            nodes[*slot] = None;
        }
        let slots = roots
            .iter()
            .enumerate()
            .map(|(slot, root)| (Arc::as_ptr(root), slot))
            .collect();
        Self {
            roots,
            nodes,
            slots,
        }
    }

    /// The scene nodes built from exactly `root`, once.
    fn take(&mut self, root: &Arc<PenNode>) -> Option<SceneNode> {
        let slot = *self.slots.get(&Arc::as_ptr(root))?;
        self.nodes[slot].take()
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
