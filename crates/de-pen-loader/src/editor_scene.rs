//! Editor-state scene builders.
//!
//! The full builder remains available for export, MCP, and preview consumers.
//! Interactive hosts use the active-page builder so inactive pages do not pay
//! ref/token expansion, layout, payload, or scene-allocation costs.

use std::borrow::Cow;
use std::collections::HashMap;

use de_editor_core::pen_node_ext::PenNodeExt;
use de_editor_core::scene_vars::VariableTable;
use jian_ops_schema::node::PenNode;
use jian_scene::layout_scene::{LayoutScene, ScenePage};

use crate::editor_state_var_table;
use crate::payload::{DocPayload, NodePayload};

/// Layer names by scene node id, as the scene builder saw them (instance
/// content under its resolved ids). The SVG export writes them as ids.
pub type SceneLayerNames = HashMap<String, String>;

/// Build a paint-only [`LayoutScene`] from every page in an editor state.
pub fn editor_state_to_layout_scene(state: &de_editor_core::EditorState) -> LayoutScene {
    layout_scene(state, None)
}

/// [`editor_state_to_layout_scene`] plus every node's layer name.
pub fn editor_state_to_layout_scene_with_names(
    state: &de_editor_core::EditorState,
) -> (LayoutScene, SceneLayerNames) {
    let mut names = SceneLayerNames::new();
    let scene = layout_scene(state, Some(&mut names));
    (scene, names)
}

/// [`editor_state_to_active_page_layout_scene`] plus the active page's
/// layer names.
pub fn editor_state_to_active_page_layout_scene_with_names(
    state: &de_editor_core::EditorState,
) -> (LayoutScene, SceneLayerNames) {
    let mut names = SceneLayerNames::new();
    let scene = active_page_layout_scene(state, None, None, Some(&mut names));
    (scene, names)
}

fn collect_names(nodes: &[NodePayload], names: &mut SceneLayerNames) {
    for node in nodes {
        if !node.name.is_empty() {
            names.insert(node.id.clone(), node.name.clone());
        }
        collect_names(&node.children, names);
    }
}

fn layout_scene(
    state: &de_editor_core::EditorState,
    names: Option<&mut SceneLayerNames>,
) -> LayoutScene {
    let mut prepared = Cow::Borrowed(&state.doc);
    if de_editor_core::ref_resolve::document_has_refs(&prepared) {
        prepared = Cow::Owned(de_editor_core::ref_resolve::resolve_refs_for_canvas(
            &prepared,
        ));
    }
    if de_editor_core::variables_resolve::document_has_tokens(&prepared) {
        prepared = Cow::Owned(
            de_editor_core::variables_resolve::resolve_document_for_canvas(
                &prepared,
                &state.ui.variables.active_theme,
            ),
        );
    }
    let payload: DocPayload = if state.editor_ui.preserve_authored_geometry {
        crate::adapter::pen_document_to_payload_preserving_geometry(&prepared).payload
    } else {
        crate::adapter::pen_document_to_payload(&prepared).payload
    };
    let var_table: VariableTable = editor_state_var_table(state);
    if let Some(names) = names {
        for page in &payload.pages {
            collect_names(&page.children, names);
        }
    }

    LayoutScene {
        pages: payload
            .pages
            .iter()
            .map(|page| ScenePage {
                id: page.id.clone(),
                name: page.name.clone(),
                children: page
                    .children
                    .iter()
                    .map(|node| crate::layout_scene::node_payload_to_scene(node, &var_table, 1.0))
                    .collect(),
                image_thumbs: state.image_thumbs.clone().into(),
            })
            .collect(),
        active_page_index: state
            .ui
            .active_page_index
            .min(payload.pages.len().saturating_sub(1)),
    }
}

/// Build the interactive editor scene for only the active page.
///
/// Page metadata stays in document order and `active_page_index` keeps its
/// canonical index, but inactive [`ScenePage`] entries have no render children.
pub fn editor_state_to_active_page_layout_scene(
    state: &de_editor_core::EditorState,
) -> LayoutScene {
    active_page_layout_scene(state, None, None, None)
}

/// [`editor_state_to_active_page_layout_scene`] for page `page_index`
/// instead of the active one (clamped like the active index): a read that
/// names one page lays out that page, not the document (#456). The scene's
/// `active_page_index` is the page laid out.
pub fn editor_state_to_page_layout_scene(
    state: &de_editor_core::EditorState,
    page_index: usize,
) -> LayoutScene {
    active_page_layout_scene(state, Some(page_index), None, None)
}

/// [`editor_state_to_active_page_layout_scene`] with only the page root
/// `root_id` laid out (the active page's other roots are left out; a root
/// id the page does not hold lays out nothing). Page roots are laid out
/// one by one, so the root's boxes match the whole-page scene; reads that
/// look at one board pay for that board instead of the page (#350).
pub fn editor_state_to_active_page_root_layout_scene(
    state: &de_editor_core::EditorState,
    root_id: &str,
) -> LayoutScene {
    active_page_layout_scene(state, None, Some(RootFilter::One(root_id)), None)
}

/// [`editor_state_to_page_layout_scene`] with only the page roots whose id
/// is in `roots`, in page order: for a comparison of two layouts that knows
/// which boards an edit reached (`de_editor_core::root_diff`).
pub fn editor_state_to_page_roots_layout_scene(
    state: &de_editor_core::EditorState,
    page_index: usize,
    roots: &std::collections::HashSet<String>,
) -> LayoutScene {
    active_page_layout_scene(
        state,
        Some(page_index),
        Some(RootFilter::Among(roots)),
        None,
    )
}

/// Which page roots a scene lays out.
enum RootFilter<'a> {
    /// The first root with this id.
    One(&'a str),
    /// Every root whose id is in the set.
    Among(&'a std::collections::HashSet<String>),
}

fn active_page_layout_scene(
    state: &de_editor_core::EditorState,
    page: Option<usize>,
    only_roots: Option<RootFilter>,
    names: Option<&mut SceneLayerNames>,
) -> LayoutScene {
    let Some(PageShell {
        mut scene,
        id,
        name,
        roots,
    }) = page_shell(state, page)
    else {
        return LayoutScene::default();
    };
    let picked = match only_roots {
        None => Cow::Borrowed(roots),
        Some(RootFilter::One(id)) => Cow::Borrowed(
            roots
                .iter()
                .find(|root| root.id_str() == id)
                .map(std::slice::from_ref)
                .unwrap_or_default(),
        ),
        Some(RootFilter::Among(ids)) => Cow::Owned(
            roots
                .iter()
                .filter(|root| ids.contains(root.id_str()))
                .cloned()
                .collect::<Vec<_>>(),
        ),
    };
    let prepared = prepare_roots(state, &picked);
    let payload = crate::adapter::pen_roots_to_page_payload(
        &id,
        &name,
        prepared.as_ref(),
        scene.active_page_index,
        state.editor_ui.preserve_authored_geometry,
    );
    let var_table = editor_state_var_table(state);
    if let Some(names) = names {
        collect_names(&payload.children, names);
    }
    let active = scene.active_page_index;
    scene.pages[active].children = payload
        .children
        .iter()
        .map(|node| crate::layout_scene::node_payload_to_scene(node, &var_table, 1.0))
        .collect();
    scene
}

/// The scene of one page before its nodes are laid out: every page's
/// metadata, and the roots of the page to lay out.
pub(crate) struct PageShell<'a> {
    pub scene: LayoutScene,
    pub id: String,
    pub name: String,
    pub roots: &'a [PenNode],
}

/// The shell for `page` (the active page when `None`); `None` for a
/// document with an empty page list.
pub(crate) fn page_shell(
    state: &de_editor_core::EditorState,
    page: Option<usize>,
) -> Option<PageShell<'_>> {
    let empty_page = |id: &str, name: &str| ScenePage {
        id: id.to_string(),
        name: name.to_string(),
        children: Vec::new(),
        image_thumbs: state.image_thumbs.clone().into(),
    };
    let (pages, active_page_index, roots) = if let Some(doc_pages) = state.doc.pages.as_ref() {
        let last = doc_pages.len().checked_sub(1)?;
        let active_page_index = page.unwrap_or(state.ui.active_page_index).min(last);
        let pages: Vec<ScenePage> = doc_pages
            .iter()
            .map(|page| empty_page(&page.id, &page.name))
            .collect();
        let roots = doc_pages[active_page_index].children.as_slice();
        (pages, active_page_index, roots)
    } else {
        let page = if state.doc.children.is_empty() {
            empty_page("n1", "Page 1")
        } else {
            empty_page("page-1", state.doc.name.as_deref().unwrap_or("Page 1"))
        };
        (vec![page], 0, state.doc.children.as_slice())
    };
    let active = &pages[active_page_index];
    Some(PageShell {
        id: active.id.clone(),
        name: active.name.clone(),
        scene: LayoutScene {
            pages,
            active_page_index,
        },
        roots,
    })
}

/// `roots` as the layout pass takes them: component instances expanded and
/// variable tokens resolved. Borrowed when the page has neither.
pub(crate) fn prepare_roots<'a>(
    state: &de_editor_core::EditorState,
    roots: &'a [PenNode],
) -> Cow<'a, [PenNode]> {
    let mut prepared = Cow::Borrowed(roots);
    if de_editor_core::ref_resolve::roots_have_refs(prepared.as_ref()) {
        prepared = Cow::Owned(if state.document_revision() == 0 {
            // A freshly loaded/imported state's registry was built from this
            // exact document. Reusing it avoids indexing every inactive page
            // on each switch. Once any canonical edit has happened the
            // registry may be a stale prototype snapshot, so preserve the old
            // live-document semantics by taking the full lookup path instead.
            de_editor_core::ref_resolve::resolve_refs_for_canvas_roots_with_components(
                prepared.as_ref(),
                &state.components,
                &state.doc,
            )
        } else {
            de_editor_core::ref_resolve::resolve_refs_for_canvas_roots(
                prepared.as_ref(),
                &state.doc,
            )
        });
    }
    resolve_tokens(state, prepared)
}

/// The variable-token half of [`prepare_roots`]. Reads the document's
/// variables and themes and the active theme, nothing else.
pub(crate) fn resolve_tokens<'a>(
    state: &de_editor_core::EditorState,
    roots: Cow<'a, [PenNode]>,
) -> Cow<'a, [PenNode]> {
    if !de_editor_core::variables_resolve::roots_have_tokens(roots.as_ref()) {
        return roots;
    }
    let mut owned = roots.into_owned();
    de_editor_core::variables_resolve::resolve_roots_for_canvas(
        &mut owned,
        &state.doc,
        &state.ui.variables.active_theme,
    );
    Cow::Owned(owned)
}

/// The laid-out size of node `id` in `scene`, in document px: what a
/// fill-sized script node runs at (#19).
pub fn scene_node_size(scene: &LayoutScene, id: &str) -> Option<(f64, f64)> {
    let node = scene.pages.iter().find_map(|page| page.find(id))?;
    Some((f64::from(node.bounds.size.x), f64::from(node.bounds.size.y)))
}
