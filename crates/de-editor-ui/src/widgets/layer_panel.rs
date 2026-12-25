//! `LayerPanel` — left-rail document tree (Pages + Layers sections).
//!
//! Its page rows and depth-flattened layer rows are built from the canonical
//! `PenNode` tree on `de_editor_core::EditorState`.

use crate::theme::Theme;
use crate::widgets::editor_state_ext::theme_for;
use crate::widgets::icons::Icon;
use crate::widgets::layer_panel_cache::{self, CachedLayerRows};
use crate::widgets::layer_panel_metrics::LayerPanelMetrics;
use crate::widgets::layer_panel_walkers::{
    apply_layer_rename, icon_for_node, kind_label, layer_regions, layers_content_width,
    pages_content_width, pages_from_state, walk, walk_excluding, LayerRegionInput, LayerRegions,
    LayerScrollSnapshot, RenameView, WalkCx,
};
use crate::widgets::WidgetId;
use crate::{Color, Rect};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::{NodeId, SelectionState};
use jian_core::text_input::TextInputState;
use std::rc::Rc;

use de_editor_core::editor_ui_state::EditorUiState;
use de_editor_core::pen_node_ext::PenNodeExt;
use de_editor_core::EditorState;
use jian_ops_schema::node::PenNode;

/// The panel's default width.
pub use de_editor_core::chrome_metrics::LEFT_PANEL_WIDTH as LAYER_PANEL_WIDTH;

/// Translate a chrome string key against the active editor locale.
fn t(ui: &EditorUiState, key: &'static str) -> &'static str {
    crate::widgets::editor_state_ext::translate(ui, key)
}

/// One row in the layers tree — flat depth-walked view.
#[derive(Debug, Clone)]
pub struct LayerItem {
    pub node_id: NodeId,
    pub label: String,
    pub kind_label: String,
    pub icon: Icon,
    pub depth: usize,
    pub has_children: bool,
    pub hidden: bool,
    pub locked: bool,
    pub collapsed: bool,
    /// True when the row can host children (Frame/Group); gates
    /// the middle drag-Into band.
    pub is_container: bool,
    /// Active inline-rename target — paints the input instead.
    pub renaming: bool,
    /// Reusable COMPONENT definition: its own icon, component colour.
    pub is_reusable: bool,
    /// Component INSTANCE (`Ref`): Diamond icon, component colour.
    pub is_instance: bool,
}

/// Pages-section row.
#[derive(Debug, Clone)]
pub struct PageItem {
    pub page_index: usize,
    pub label: String,
    pub active: bool,
    pub renaming: bool,
    /// How many layers sit at the page's top level, as painted.
    pub count: String,
}

/// What the tree paints that the editor theme has no slot for.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LayerColors {
    /// Ground of a selected row.
    pub selected: Color,
    /// Icon and name of a component or an instance, selected or not.
    pub component: Color,
    /// A page's count, a hidden layer's name.
    pub quiet: Color,
}

impl LayerColors {
    fn new(mode: de_editor_core::ThemeMode) -> Self {
        let palette = crate::widgets::home_surface::HomePalette::for_mode(mode);
        Self {
            selected: palette.selection_wash,
            component: palette.component,
            quiet: palette.text_3,
        }
    }
}

pub struct LayerPanel {
    pub id: WidgetId,
    /// Cached, styling-neutral row models (shared via `Rc`; a cache hit
    /// is a refcount bump, not a per-row re-allocation).
    pub pages: Rc<Vec<PageItem>>,
    pub items: Rc<Vec<LayerItem>>,
    pub theme: Theme,
    pub(crate) colors: LayerColors,
    pub(crate) metrics: LayerPanelMetrics,
    pub pages_label: &'static str,
    pub layers_label: &'static str,
    pub drop_target: Option<DropTarget>,
    pub drag_ghost: Option<(LayerItem, f32)>,
    pub now_ms: u64,
    pub rename_input: Option<TextInputState>,
    /// Live styling overlay — selection + hover are applied at paint /
    /// hit-test time so they never invalidate the cached row model.
    pub selection: SelectionState,
    pub hovered_layer: Option<NodeId>,
    pub hovered_page: Option<usize>,
    /// Scroll state for the bounded Pages / Layers regions.
    pub pages_scroll: LayerScrollSnapshot,
    pub layers_scroll: LayerScrollSnapshot,
}

impl LayerPanel {
    /// Allocate a process-unique owner id for a persistent host's
    /// LayerPanel cache slot (mirrors `AIChatPlaceholder::next_owner`).
    /// A host pulls an id at construction, passes it to
    /// [`Self::from_editor_owned`] on paint and event paths, and pulls a FRESH
    /// id after every whole-document replacement
    /// (`force_rotate_layer_panel_owner`) — ids are stable only between
    /// replacements.
    pub fn next_layer_panel_owner() -> u64 {
        layer_panel_cache::next_owner()
    }

    /// Build the panel from the editor state via the CACHE-BYPASS path —
    /// always a fresh walk that never touches the shared slot. Used primarily
    /// by unit tests and one-off callers without a persistent owner. Hosts call
    /// [`Self::from_editor_owned`] for paint and event-time hit tests so those
    /// paths share the same row model.
    pub fn from_editor(state: &EditorState) -> Self {
        Self::from_editor_owned(state, layer_panel_cache::UNOWNED)
    }

    /// Owner-scoped build for a persistent host's paint and event paths.
    /// Resolves the row model through the thread-local cache scoped to
    /// `owner`; rebuilds only when the document revision / active page /
    /// collapsed set / rename draft change. Selection + hover are applied as
    /// a live overlay (see `layer_panel_cache`), so a selection-/hover-only
    /// change reuses the cached rows.
    pub fn from_editor_owned(state: &EditorState, owner: u64) -> Self {
        let metrics = LayerPanelMetrics::of(state.editor_ui.chrome_density);
        let rows =
            layer_panel_cache::resolve_owned(owner, state, || build_layer_rows(state, metrics));
        Self::assemble(
            state,
            metrics,
            rows.pages.clone(),
            rows.items.clone(),
            rows.pages_content_width,
            rows.layers_content_width,
        )
    }

    /// Live selection overlay — true when `id` is in the editor
    /// selection. Paint / hit-test read this instead of a baked flag so
    /// selection changes never invalidate the cached row model.
    pub fn is_row_selected(&self, id: &NodeId) -> bool {
        self.selection.contains(id)
    }

    /// Live hover overlay for a layer row.
    pub fn is_row_hovered(&self, id: &NodeId) -> bool {
        self.hovered_layer.as_ref() == Some(id)
    }

    /// Live hover overlay for a page row.
    pub fn is_page_hovered(&self, page_index: usize) -> bool {
        self.hovered_page == Some(page_index)
    }

    /// Assemble a panel from an already-built (cached or fresh) row model,
    /// stamping the live styling overlay + scroll snapshots + chrome.
    fn assemble(
        state: &EditorState,
        metrics: LayerPanelMetrics,
        pages: Rc<Vec<PageItem>>,
        items: Rc<Vec<LayerItem>>,
        pages_content_width: f32,
        layers_content_width: f32,
    ) -> Self {
        Self {
            id: WidgetId::new(1000),
            pages,
            items,
            theme: theme_for(&state.editor_ui),
            colors: LayerColors::new(state.editor_ui.effective_theme_mode()),
            metrics,
            pages_label: t(&state.editor_ui, "pages.title"),
            layers_label: t(&state.editor_ui, "layers.title"),
            drop_target: None,
            drag_ghost: None,
            now_ms: 0,
            rename_input: state.ui.layer_rename.as_ref().map(|r| r.input.clone()),
            selection: state.selection.clone(),
            hovered_layer: state.editor_ui.hovered_layer_id.clone(),
            hovered_page: state.editor_ui.hovered_page_index,
            pages_scroll: LayerScrollSnapshot::new(
                state.editor_ui.layer_pages_scroll,
                state.editor_ui.layer_pages_h_scroll,
                pages_content_width,
            ),
            layers_scroll: LayerScrollSnapshot::new(
                state.editor_ui.layer_layers_scroll,
                state.editor_ui.layer_layers_h_scroll,
                layers_content_width,
            ),
        }
    }

    /// Floating ghost row for the dragged source — host paints it
    /// at the cursor's y. None when the source isn't on the
    /// active page.
    pub fn ghost_item_for(state: &EditorState, source: &NodeId) -> Option<LayerItem> {
        let node = de_editor_core::walkers::find_node(state.active_children(), source)?;
        let base = node.base();
        Some(LayerItem {
            node_id: source.clone(),
            // Name-or-kind fallback, same as `item_for` (TS `name ?? type`)
            // so a nameless node's drag ghost isn't blank.
            label: base
                .name
                .clone()
                .unwrap_or_else(|| kind_label(node).to_string()),
            kind_label: kind_label(node).to_string(),
            icon: icon_for_node(node),
            depth: 0,
            has_children: node.children().map(|c| !c.is_empty()).unwrap_or(false),
            hidden: base.visible == Some(false),
            locked: base.locked.unwrap_or(false),
            collapsed: state.editor_ui.collapsed_layers.contains(source),
            // Reparent-into drop targets match TS CONTAINER_TYPES
            // (layer-panel.tsx:14 — frame/group/rectangle/ref).
            is_container: matches!(
                node,
                PenNode::Frame(_)
                    | PenNode::Group(_)
                    | PenNode::Boolean(_)
                    | PenNode::Rectangle(_)
                    | PenNode::Ref(_)
            ),
            renaming: false,
            is_reusable: matches!(node, PenNode::Frame(f) if f.reusable == Some(true)),
            is_instance: matches!(node, PenNode::Ref(_)),
        })
    }

    /// Panel for a drag-in-progress — layer list excludes the
    /// dragged source's subtree, mirroring the post-commit layout
    /// so `drop_target_at` returns y values that match where the
    /// source lands after reorder.
    pub fn from_editor_with_drag_source(state: &EditorState, drag_source: &NodeId) -> Self {
        // Active drag rows bypass the idle cache because their source subtree
        // is excluded; selection and hover still overlay via `assemble`.
        let rename = RenameView::from_state(state);
        let pages = pages_from_state(state, &rename);
        let cx = WalkCx::from_state(state);
        let mut items = Vec::new();
        for child in state.active_children() {
            walk_excluding(child, &cx, drag_source, 0, &mut items);
        }
        apply_layer_rename(&mut items, &rename);
        let metrics = LayerPanelMetrics::of(state.editor_ui.chrome_density);
        let pages_content_width = pages_content_width(&pages, LAYER_PANEL_WIDTH, metrics);
        let layers_content_width = layers_content_width(&items, LAYER_PANEL_WIDTH, metrics);
        Self::assemble(
            state,
            metrics,
            Rc::new(pages),
            Rc::new(items),
            pages_content_width,
            layers_content_width,
        )
    }

    pub fn empty() -> Self {
        Self {
            id: WidgetId::new(1000),
            pages: Rc::new(Vec::new()),
            items: Rc::new(Vec::new()),
            theme: Theme::dark(),
            metrics: LayerPanelMetrics::of(ChromeDensity::default()),
            colors: LayerColors::new(de_editor_core::ThemeMode::Dark),
            // No editor state (and therefore no locale) is reachable in
            // the empty skeleton — route through the canonical English
            // table instead of hardcoding literals.
            pages_label: de_i18n::translate(de_editor_core::Locale::EnUs, "pages.title"),
            layers_label: de_i18n::translate(de_editor_core::Locale::EnUs, "layers.title"),
            drop_target: None,
            drag_ghost: None,
            now_ms: 0,
            rename_input: None,
            selection: SelectionState::empty(),
            hovered_layer: None,
            hovered_page: None,
            pages_scroll: LayerScrollSnapshot::default(),
            layers_scroll: LayerScrollSnapshot::default(),
        }
    }

    pub(crate) fn intrinsic_height(&self) -> f32 {
        let m = &self.metrics;
        let header = m.section_header_height + m.header_gap;
        let pages_h = header + self.pages.len() as f32 * m.page_row_height;
        let layers_h = header + self.items.len().max(1) as f32 * m.layer_row_height;
        pages_h + m.section_gap + layers_h + m.edge_pad * 2.0
    }

    /// Bounded Pages / Layers scroll-region geometry for `rect` —
    /// the single source paint + hit-test + drop-target derive from.
    /// `pub` so the host's wheel handler can route a scroll to the
    /// region under the cursor.
    pub fn regions(&self, rect: Rect) -> LayerRegions {
        layer_regions(LayerRegionInput {
            rect,
            pages_len: self.pages.len(),
            items_len: self.items.len(),
            pages: self.pages_scroll,
            layers: self.layers_scroll,
            metrics: self.metrics,
        })
    }
}

/// Walk the active page into the styling-neutral row model the cache
/// stores: page rows + depth-flattened layer rows + both content widths.
/// This is the expensive per-frame work (tree walk + per-node `String`
/// allocation + label measurement) the cache exists to skip.
fn build_layer_rows(state: &EditorState, metrics: LayerPanelMetrics) -> CachedLayerRows {
    let rename = RenameView::from_state(state);
    let pages = pages_from_state(state, &rename);
    let cx = WalkCx::from_state(state);
    let mut items = Vec::new();
    for child in state.active_children() {
        walk(child, &cx, 0, &mut items);
    }
    apply_layer_rename(&mut items, &rename);
    let pages_content_width = pages_content_width(&pages, LAYER_PANEL_WIDTH, metrics);
    let layers_content_width = layers_content_width(&items, LAYER_PANEL_WIDTH, metrics);
    CachedLayerRows {
        pages: Rc::new(pages),
        items: Rc::new(items),
        pages_content_width,
        layers_content_width,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayerPanelHit {
    Page(usize),
    Layer(NodeId),
    ToggleHidden(NodeId),
    ToggleLocked(NodeId),
    ToggleCollapsed(NodeId),
    AddPage,
    DeletePage(usize),
    /// The Layers header's search: the Find layers palette.
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropPosition {
    Before,
    After,
    Into,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DropTarget {
    pub anchor: NodeId,
    pub position: DropPosition,
    pub indicator_y: f32,
}
