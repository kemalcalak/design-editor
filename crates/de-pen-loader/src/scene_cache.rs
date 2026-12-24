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
use de_editor_core::{share_nodes, EditorState};
use jian_ops_schema::node::PenNode;
use jian_scene::layout_scene::{LayoutScene, SceneNode};
use std::collections::HashMap;
use std::hash::RandomState;
use std::sync::Arc;

use crate::editor_scene::{page_shell, PageShell};
use crate::root_builds::{
    build_roots, components_unchanged, history_roots, keep_components, BuiltInputs, BuiltRoot,
    Components,
};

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
    components: Components,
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
        let inputs = BuiltInputs::of(state, state.ui.active_page_index);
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

        #[cfg(test)]
        self.kept_ids.extend(
            roots
                .iter()
                .zip(&kept)
                .filter(|(_, kept)| kept.is_some())
                .map(|(root, _)| root.id_str().to_owned()),
        );
        let Some((done, looked_up)) =
            build_roots(state, inputs, &roots, kept, &self.hasher, |nodes| nodes)
        else {
            #[cfg(test)]
            self.kept_ids.clear();
            *scene = crate::editor_state_to_active_page_layout_scene(state);
            return;
        };
        let mut built = Vec::with_capacity(roots.len());
        let mut children = Vec::with_capacity(roots.len());
        for (facts, nodes) in done {
            built.push(facts);
            children.extend(nodes);
        }
        let components = keep_components(page.components, components_same, looked_up);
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
