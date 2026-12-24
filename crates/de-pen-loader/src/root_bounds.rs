//! What each root of a page covers on the canvas, kept between measurements.
//!
//! An insert at the page root needs the free space beside the boards that are
//! there, and laying all of them out for it is most of what such a write
//! costs on a large page. Like the canvas scene cache, a root is laid out
//! again only when it is not deep-equal to the one measured before, or when
//! something it was measured with changed (`root_builds`). Nothing here goes
//! by the document's revision, so a document written in place, a trial that
//! was thrown away or another file is measured as it is.

use std::collections::HashMap;
use std::hash::RandomState;
use std::sync::Arc;

use de_editor_core::geometry::DocRect;
use de_editor_core::{share_nodes, EditorState};
use jian_ops_schema::node::PenNode;
use jian_scene::layout_scene::SceneNode;

use crate::editor_scene::page_shell;
use crate::root_builds::{
    build_roots, components_unchanged, history_roots, keep_components, BuiltInputs, BuiltRoot,
    Components,
};

/// The id of every top-level canvas node of a page and what it covers with
/// its descendants, in page order.
pub type PageBounds = Vec<(String, DocRect)>;

/// The page last measured. Holds its authored roots, shared with the undo
/// history wherever equal.
#[derive(Default)]
pub struct RootBounds {
    inputs: Option<BuiltInputs>,
    roots: Vec<(Arc<PenNode>, BuiltRoot, PageBounds)>,
    components: Components,
    hasher: RandomState,
    /// How many roots the last measurement kept.
    #[cfg(test)]
    kept: usize,
}

impl RootBounds {
    /// The bounds of page `page_index`'s roots, exactly those of
    /// [`crate::editor_state_to_page_layout_scene`].
    pub fn measure(&mut self, state: &EditorState, page_index: usize) -> PageBounds {
        #[cfg(test)]
        {
            self.kept = 0;
        }
        let whole_page = || {
            let scene = crate::editor_state_to_page_layout_scene(state, page_index);
            scene
                .active_page()
                .map(|page| bounds_of(&page.children))
                .unwrap_or_default()
        };
        let Some(shell) = page_shell(state, Some(page_index)) else {
            return Vec::new();
        };
        // At revision 0 instances expand from the component registry.
        if state.document_revision() == 0 {
            return whole_page();
        }
        let page_index = shell.scene.active_page_index;
        let inputs = BuiltInputs::of(state, page_index);
        let old = std::mem::take(&mut self.roots);
        let components = std::mem::take(&mut self.components);
        let same_context = self
            .inputs
            .take()
            .is_some_and(|old| old.same_context(&inputs));
        let (old, components) = if same_context {
            (old, components)
        } else {
            (Vec::new(), Vec::new())
        };

        let measured: Vec<Arc<PenNode>> = old.iter().map(|(root, ..)| root.clone()).collect();
        let known = if measured.is_empty() {
            history_roots(state, page_index).unwrap_or_default()
        } else {
            &measured
        };
        let roots = share_nodes(shell.roots, known);
        let components_same = components_unchanged(&components, state);
        // By address: `measured` holds on to the nodes, so none is reused.
        let mut by_root: HashMap<*const PenNode, (BuiltRoot, PageBounds)> = old
            .into_iter()
            .map(|(root, built, bounds)| (Arc::as_ptr(&root), (built, bounds)))
            .collect();
        let kept: Vec<_> = roots
            .iter()
            .map(|root| {
                by_root
                    .remove(&Arc::as_ptr(root))
                    .filter(|(built, _)| components_same || !built.has_refs)
            })
            .collect();
        #[cfg(test)]
        {
            self.kept = kept.iter().flatten().count();
        }
        let built = build_roots(state, &inputs, &roots, kept, &self.hasher, |nodes| {
            bounds_of(&nodes)
        });
        let Some((built, looked_up)) = built else {
            return whole_page();
        };
        self.components = keep_components(components, components_same, looked_up);
        self.inputs = Some(inputs);
        self.roots = roots
            .into_iter()
            .zip(built)
            .map(|(root, (built, bounds))| (root, built, bounds))
            .collect();
        self.roots
            .iter()
            .flat_map(|(.., bounds)| bounds.iter().cloned())
            .collect()
    }
}

fn bounds_of(nodes: &[SceneNode]) -> PageBounds {
    nodes
        .iter()
        .map(|node| {
            let covers = node.aggregate_bounds();
            let bounds = DocRect {
                x: f64::from(covers.origin.x),
                y: f64::from(covers.origin.y),
                w: f64::from(covers.size.x),
                h: f64::from(covers.size.y),
            };
            (node.id.clone(), bounds)
        })
        .collect()
}

#[cfg(test)]
#[path = "root_bounds_tests.rs"]
mod tests;
