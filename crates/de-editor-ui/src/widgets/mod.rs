//! Widget facade for shell-core (Step 1b §1.4 — widget logic lives here so
//! both shell-native and shell-web reuse it; only RenderBackend / DOM event
//! mapping / accesskit DOM mirror are platform-owned).
//!
//! Two layers in one module:
//!
//! - **Primitives** (Phase B1+B2): the remaining OP-local building blocks
//!   `TreeWidget` / `PropertyRow`.
//! - **Compositions** (Step 2): `LayerPanel` / `PropertyPanel` /
//!   `Toolbar` — view models built from an `de_editor_core::EditorState`
//!   that compose the primitives into the actual editor UI surface.
//!   These were briefly housed in a `chrome/` submodule; the name
//!   collided with the higher-level "OP chrome = design-editor-shell"
//!   architectural term, so they live alongside the primitives now
//!   (every entry here `impl Widget`, primitives + compositions
//!   alike).

use crate::{Point2D, Rect, RenderBackend};

/// Minimum width (in CSS / physical px) below which the editor-UI
/// host paints the Toolbar only and skips the LayerPanel /
/// CanvasViewport / PropertyPanel rails. Single canonical
/// definition consumed by both `design-editor-shell-web::WidgetHost`
/// and `design-editor-shell-native::WidgetHostNative` so they stay in
/// lock-step (codex Step 3 R1 BLOCK fix — was duplicated as
/// `const MIN_RAIL_WIDTH` in each host).
pub const MIN_RAIL_WIDTH: f32 = 80.0;

// Phase B primitives.
pub(crate) mod button;
pub(crate) mod chrome_buttons;
pub mod chrome_density;
pub mod prop_row;
pub mod tree;

// Step 2 compositions (built on top of the primitives, driven by
// `de_editor_core::EditorState`).
pub(crate) mod font_picker_cache;
pub mod home_surface;
pub mod layer_context_menu;
pub mod layer_panel;
pub(crate) mod layer_panel_cache;
#[cfg(test)]
mod layer_panel_depth_tests;
mod layer_panel_hit;
mod layer_panel_instance_rows;
#[cfg(test)]
mod layer_panel_label_tests;
mod layer_panel_metrics;
pub mod layer_panel_name_tooltip;
mod layer_panel_paint;
#[cfg(test)]
mod layer_panel_tests;
mod layer_panel_walkers;
mod layer_panel_widget;
pub mod path_anchor_context_menu;
pub mod prompt_center_panel;
pub use home_surface::{HomeLayout, HomeSurface, HOME_TOPBAR_H};
pub mod workspace_surface;
pub use workspace_surface::{
    family_has_strip, family_views, layout_for as workspace_layout_for, workspace_enter,
    WorkspaceLayout, WorkspaceSurface,
};
pub(crate) mod prompt_center_previews;
pub mod scene_template_panel;
pub use scene_template_panel::{
    SceneTemplateHit, SceneTemplatePanel, SCENE_TEMPLATE_CLOSE_HOVER, SCENE_TEMPLATE_CONTENT_MAX_W,
    SCENE_TEMPLATE_GALLERY_INSET, SCENE_TEMPLATE_SCRIM,
};
pub mod asset_center_style_cards;
#[cfg(test)]
mod asset_center_style_import_tests;
mod asset_center_style_layout;
#[cfg(test)]
mod asset_center_tab_tests;
mod asset_center_template_cards;
mod panel_control_metrics;
mod panel_controls;
#[cfg(test)]
mod prompt_center_shared_flow_tests;
pub mod property_panel;
pub mod property_panel_action;
pub mod property_panel_annotation;
mod property_panel_appearance;
pub mod property_panel_browser;
pub mod property_panel_code;
pub mod property_panel_code_chips;
pub mod property_panel_commit;
pub mod property_panel_component_props;
#[cfg(test)]
mod property_panel_component_props_tests;
mod property_panel_component_sections;
pub mod property_panel_compositing;
pub mod property_panel_corner;
pub mod property_panel_corner_smoothing;
pub mod property_panel_cut_labels;
#[cfg(test)]
mod property_panel_density_tests;
pub mod property_panel_dispatch;
mod property_panel_dispatch_interactions;
mod property_panel_dispatch_paint;
pub mod property_panel_dispatch_support;
pub mod property_panel_effects;
pub mod property_panel_export;
#[cfg(test)]
mod property_panel_export_tests;
pub(crate) mod property_panel_field;
pub mod property_panel_fill;
mod property_panel_fill_body;
mod property_panel_fill_image_body;
pub mod property_panel_fill_menu;
mod property_panel_fill_mesh_shader;
mod property_panel_fill_picker;
#[cfg(test)]
mod property_panel_fill_tests;
pub mod property_panel_flex;
#[cfg(test)]
mod property_panel_flex_grid_tests;
pub mod property_panel_header;
pub mod property_panel_icon;
#[cfg(test)]
mod property_panel_icon_tests;
pub mod property_panel_image_assets;
#[cfg(test)]
mod property_panel_image_assets_tests;
pub mod property_panel_image_fill;
#[cfg(test)]
mod property_panel_image_fill_tests;
pub mod property_panel_image_node;
pub mod property_panel_image_popovers;
mod property_panel_image_preview;
pub mod property_panel_image_ratio;
#[cfg(test)]
mod property_panel_image_ratio_tests;
pub mod property_panel_input_layout;
pub mod property_panel_inputs;
pub mod property_panel_instance;
#[cfg(test)]
mod property_panel_instance_tests;
pub mod property_panel_interactions;
pub mod property_panel_interactions_menu;
pub(crate) mod property_panel_interactions_overlay;
pub mod property_panel_layout;
pub mod property_panel_layout_menu;
pub mod property_panel_layout_ops;
#[cfg(test)]
mod property_panel_mesh_lattice_tests;
pub(crate) mod property_panel_mode_popover;
pub mod property_panel_motion;
#[cfg(test)]
mod property_panel_multi_select_tests;
mod property_panel_overlay_hit;
mod property_panel_page;
#[cfg(test)]
mod property_panel_paint_options_tests;
mod property_panel_path_ops;
mod property_panel_position;
#[cfg(test)]
mod property_panel_press_tests;
pub mod property_panel_scale;
pub mod property_panel_script;
pub mod property_panel_section_tops;
pub mod property_panel_sections;
pub(crate) mod property_panel_segments;
pub mod property_panel_shader_body;
pub mod property_panel_slots;
#[cfg(test)]
mod property_panel_slots_tests;
pub mod property_panel_snapshot;
pub mod property_panel_stroke;
pub mod property_panel_stroke_ends;
#[cfg(test)]
mod property_panel_stroke_ends_tests;
pub(crate) mod property_panel_stroke_style;
#[cfg(test)]
mod property_panel_stroke_style_tests;
#[cfg(test)]
mod property_panel_stroke_tests;
#[cfg(test)]
mod property_panel_test_support;
#[cfg(test)]
mod property_panel_tests;
pub mod property_panel_text;
pub(crate) mod property_panel_text_input;
#[cfg(test)]
mod property_panel_text_stroke_tests;
#[cfg(test)]
mod property_panel_text_tests;
pub mod property_panel_typography;
pub mod property_panel_variants;
#[cfg(test)]
mod property_panel_variants_tests;
#[cfg(test)]
mod property_panel_vector_fidelity_tests;
pub mod property_panel_video;
#[cfg(test)]
mod property_panel_video_tests;
pub mod property_panel_visibility;
#[cfg(test)]
mod property_panel_wash_tests;
pub mod property_panel_widget;
#[cfg(test)]
mod property_panel_widget_tests;
mod scene_template_card_actions;
mod scene_template_card_paint;
mod scene_template_caret;
mod scene_template_hit;
mod scene_template_panel_paint;
pub(crate) mod scene_template_previews;
mod scene_template_style_geometry;
mod scene_template_style_import;
mod scene_template_style_paint;
mod scene_template_user_layout;
pub mod text_input;
pub(crate) mod text_input_backend;
pub mod text_metrics;
mod text_selection;
pub mod toolbar;

// Step 3 — center canvas that renders document nodes as actual
// visual primitives (frame fills, rect strokes, text strings).
pub mod canvas_actions;
mod canvas_agent_cursor;
mod canvas_agent_cursor_look;
mod canvas_agent_cursor_motion;
#[cfg(test)]
mod canvas_agent_cursor_motion_tests;
#[cfg(test)]
mod canvas_agent_cursor_presence_tests;
#[cfg(test)]
mod canvas_agent_cursor_tests;
#[cfg(test)]
mod canvas_agent_scan_gate_tests;
mod canvas_frame_labels;
mod canvas_generation_scan;
#[cfg(test)]
mod canvas_generation_scan_tests;
pub mod canvas_generation_visibility;
// `pub` so the native host can repaint just the animated regions (#208).
pub mod canvas_animation_regions;
pub mod canvas_grid_overlay;
pub mod canvas_layout_transition;
pub mod canvas_measure_overlay;
pub mod canvas_overlay_transform;
mod canvas_path_overlay;
mod canvas_pixel_grid;
pub mod canvas_prototype_links;
mod canvas_selection_overlay;
mod canvas_vector_edit_overlay;
// `pub` so both hosts can read the animated-shader flag after paint.
pub mod canvas_shader_clock;
mod canvas_shader_decls;
mod canvas_shader_images;
mod canvas_shader_textures;
// Interaction mode of a browser node (#324): routing both hosts share.
pub mod browser_interact_flow;
// Browser nodes as embedded pages in Preview (#324): paint record + input.
pub mod browser_preview;
// `pub` so both hosts can track the pointer for pointer-reactive shaders.
pub mod browser_render_queue;
pub mod browser_stream_queue;
pub mod browser_textures;
pub mod canvas_annotation;
pub mod canvas_browser;
mod canvas_placeholder;
pub mod canvas_shader_pointer;
#[cfg(test)]
mod canvas_still_overlay_tests;
pub mod canvas_text_edit;
// `pub` for the hosts' frame hooks (#208).
pub mod canvas_text_layout_memo;
pub(crate) mod canvas_text_wrap;
pub mod canvas_viewport;
mod canvas_viewport_background;
mod canvas_viewport_corner_path;
mod canvas_viewport_fill_layers;
mod canvas_viewport_grid;
// `pub` for the remote-image miss-queue API (`take_remote_image_requests`
// / `store_remote_image_bytes` / …) the desktop host drains per frame;
// the paint entry point itself stays `pub(super)`.
pub mod canvas_viewport_image;
pub mod canvas_viewport_overlay;
pub mod canvas_viewport_paint;
#[cfg(test)]
mod canvas_viewport_paint_pop_tests;
pub(crate) mod canvas_viewport_stroke_paint;
mod canvas_viewport_text;
mod canvas_viewport_text_fill;
mod canvas_viewport_text_stroke;
mod canvas_viewport_widget;
pub mod preview_browser_bar;
pub mod preview_device_switcher;
pub mod scene_paint_options;
pub mod screen_switcher_pills;

// Phase 6 — shell-core-side `theme()` / `t()` derivations over
// `de_editor_core::EditorUiState` for widgets ported off `Document`.
pub mod editor_state_ext;

// Host-shared press/click dispatch flows (native + web widget hosts).
pub mod chat_click_flow;
pub mod chrome_hit;
pub mod chrome_tooltip;
pub mod cursor_hover_flow;
pub mod drag_flow;
mod drag_flow_index;
mod drag_flow_reading;
pub mod floating_panels;
pub mod host_canvas_geometry;
pub mod host_frame_bookkeeping;
pub mod host_overlay_geometry;
pub mod image_crop_flow;
pub mod image_popover_input_flow;
pub mod images_tab;
pub mod label_widths;
mod layer_context_flow;
pub mod press_flow;
mod prompt_center_press_flow;
mod scene_template_press_flow;
pub mod scroll_flow;
pub mod vector_edit_view;

// Step 4 — icon glyph drawer for editor chrome (lucide-flavored line art).
pub mod icon_catalog;
pub mod icon_catalog_aliases;
// Runtime-loaded Material Symbols + phosphor catalogs, and the family / weight
// resolution every `icon_font` paint goes through (#4).
pub mod icon_catalog_extended;
pub mod icon_family;
pub mod icons;
mod icons_font_node;
mod icons_import;
mod icons_lookup;
#[cfg(test)]
mod icons_tests;
// Lucide d-string data — extracted as a sibling so `icons.rs` stays
// under the 800-line cap as more first-party glyphs are added.
mod icons_data;

// Step 5 — brand logos for agent provider cards (filled SVG paths,
// not lucide stroke art). Sourced verbatim from `apps/web/src/
// components/icons/*-logo.tsx`.
pub mod brand_icons;
pub mod design_editor_mark;

// Step 4 — extra editor-chrome widgets (TS app parity).
mod agent_settings_acp_detail;
mod agent_settings_agents;
mod agent_settings_agents_list;
mod agent_settings_api_detail;
mod agent_settings_caret;
mod agent_settings_cli_detail;
#[cfg(test)]
mod agent_settings_connect_tests;
mod agent_settings_controls;
mod agent_settings_detail_chrome;
#[cfg(test)]
mod agent_settings_embed_tests;
#[cfg(test)]
mod agent_settings_external_cli_tests;
mod agent_settings_focus_geometry;
pub mod agent_settings_fonts;
pub mod agent_settings_general;
mod agent_settings_general_memory;
pub mod agent_settings_i18n;
pub mod agent_settings_images;
mod agent_settings_images_parts;
mod agent_settings_install_command;
pub mod agent_settings_mcp;
mod agent_settings_mcp_servers;
mod agent_settings_metrics;
pub mod agent_settings_panel;
mod agent_settings_panel_geometry;
#[cfg(test)]
mod agent_settings_panel_tests;
mod agent_settings_press_agents;
pub mod agent_settings_press_entries;
pub mod agent_settings_press_flow;
pub mod agent_settings_press_focus;
#[cfg(test)]
mod agent_settings_row_layout_tests;
mod agent_settings_rows;
mod agent_settings_shortcuts;
mod agent_settings_switch;
pub(crate) mod ai_chat_chip_row;
pub(crate) mod ai_chat_chrome;
pub(crate) mod ai_chat_composer;
pub(crate) mod ai_chat_composer_hit;
mod ai_chat_composer_paint;
mod ai_chat_composer_run;
#[cfg(test)]
mod ai_chat_composer_tests;
mod ai_chat_composer_text;
pub(crate) mod ai_chat_context_panel;
mod ai_chat_hit;
pub(crate) mod ai_chat_input_text;
pub mod ai_chat_mcp_notice;
pub(crate) mod ai_chat_mention_popup;
pub mod ai_chat_model_picker;
#[cfg(test)]
mod ai_chat_model_picker_tests;
pub mod ai_chat_panel;
pub mod ai_chat_panel_controls;
mod ai_chat_panel_footer;
pub(crate) mod ai_chat_panel_header;
mod ai_chat_panel_hit;
mod ai_chat_panel_menus;
mod ai_chat_panel_minimized;
pub mod ai_chat_panel_paint;
pub(crate) mod ai_chat_permission_prompt;
pub(crate) mod ai_chat_plus_menu;
pub(crate) mod ai_chat_session_menu;
pub mod ai_chat_style_card;
pub(crate) mod ai_chat_style_receipt;
pub(crate) mod ai_chat_text_size;
pub(crate) mod ai_chat_thinking_toggle;
pub(crate) mod ai_chat_tool_verbs;
pub mod ai_chat_transcript;
pub(crate) mod ai_chat_transcript_activity;
#[cfg(test)]
mod ai_chat_transcript_apply_tests;
pub(crate) mod ai_chat_transcript_cache;
pub(crate) mod ai_chat_transcript_design;
pub(crate) mod ai_chat_transcript_flow;
pub(crate) mod ai_chat_transcript_hit;
pub(crate) mod ai_chat_transcript_identity;
#[cfg(test)]
mod ai_chat_transcript_identity_tests;
pub(crate) mod ai_chat_transcript_paint_parts;
pub(crate) mod ai_chat_transcript_richtext;
pub(crate) mod ai_chat_transcript_selection;
pub(crate) mod ai_chat_transcript_status;
pub(crate) mod ai_chat_transcript_steps;
pub(crate) mod ai_chat_transcript_text;
pub(crate) mod ai_chat_transcript_tools;
pub mod align_toolbar;
pub mod color_picker;
pub mod command_palette_flow;
mod command_palette_icons;
pub mod command_palette_panel;
#[cfg(test)]
mod command_palette_panel_tests;
mod component_browser_kits;
mod component_browser_libraries;
pub mod component_browser_panel;
mod component_browser_pills;
pub mod deck_boards;
pub(crate) mod design_md_line_cache;
pub mod design_md_markdown;
pub mod design_md_panel;
#[cfg(test)]
mod design_md_panel_tests;
mod design_md_wrap;
pub mod editor_toast;
pub mod editor_toast_flow;
#[cfg(test)]
mod editor_toast_tests;
pub mod export_dialog;
pub mod export_menu_rows;
pub mod export_quick_menu;
pub mod figma_import;
pub mod figma_import_progress;
pub mod file_drop_overlay;
pub mod file_menu;
pub mod file_pill;
pub mod git_panel;
mod git_panel_clone;
mod git_panel_commit_card;
mod git_panel_diff;
mod git_panel_empty;
mod git_panel_hit;
mod git_panel_menus;
mod git_panel_ready;
mod git_panel_remotes;
mod git_panel_resolve;
mod git_panel_ssh_keys;
mod git_panel_status;
#[cfg(test)]
mod git_panel_tests;
mod git_panel_text;
mod git_panel_tracked_picker;
#[cfg(test)]
mod git_panel_tracked_picker_tests;
pub mod html_import_diagnostics_flow;
pub mod html_import_diagnostics_panel;
#[cfg(test)]
mod html_import_diagnostics_panel_tests;
pub mod icon_picker_panel;
pub mod ime_preedit_overlay;
pub mod import_menu;
mod line_break;
pub mod locale_picker;
pub mod marquee_flow;
pub(crate) mod menu_paint;
pub mod missing_fonts_flow;
pub mod missing_fonts_panel;
mod missing_fonts_row;
pub mod page_menu;
pub mod panel_toggle;
pub mod properties_card;
pub mod property_panel_color_variables;
#[cfg(test)]
mod property_panel_color_variables_tests;
pub mod rename_layers_flow;
pub mod rename_layers_panel;
#[cfg(test)]
mod rename_layers_panel_tests;
pub mod shader_source_editor;
pub mod shape_picker;
pub mod slides_panel;
pub mod slides_panel_actions;
pub mod slides_panel_flow;
pub mod slideshow_toolbar;
pub mod status_bar;
mod text_input_measured;
pub mod tool_rail_tooltip;
pub mod tooltip;
pub mod update_modal;
pub mod variables_panel;
pub mod variables_panel_geometry_flow;
mod variables_preset_menu;
pub mod whats_new_flow;
pub mod whats_new_modal;
pub mod window_strip;

// Test-support: shared RenderBackend stubs (never ships in non-test builds).
#[cfg(test)]
mod agent_settings_width_tests;
#[cfg(test)]
mod chrome_family_paint_tests;
#[cfg(test)]
mod floating_chrome_width_tests;
#[cfg(test)]
pub(crate) mod label_fit_test_support;
#[cfg(test)]
pub(crate) mod test_capture_backend;
#[cfg(test)]
pub(crate) mod test_family_gap_backend;
#[cfg(test)]
mod text_metrics_paint_tests;

pub use prop_row::PropertyRow;
pub use text_input::TextInputWidget;
pub use tree::{TreeItem, TreeWidget};

pub use layer_panel::{LayerItem, LayerPanel};
pub use property_panel::{EffectAddMenuHit, FontWeightChoice, PropertyPanel, PropertyPanelAction};
pub use property_panel_interactions::InteractionMenuHit;
pub use toolbar::Toolbar;

pub use canvas_layout_transition::{CanvasLayoutTransition, CANVAS_LAYOUT_TRANSITION_MS};
pub use canvas_viewport::{
    arc_handle_positions, path_handle_positions, rotate_point, rotation_corner_at_point,
    selection_handle_at_point, ArcHandle, CanvasNodeDragOverlay, CanvasViewport, SelectionHandle,
};
pub use canvas_viewport_paint::{paint_scene_page, paint_scene_page_without_video_badge};
pub use canvas_viewport_widget::widget_text_inset_left;
pub use preview_browser_bar::PreviewBrowserBar;
pub use preview_device_switcher::PreviewDeviceSwitcher;
pub use scene_paint_options::{paint_scene_page_with, paint_scene_subtree, PaintSceneOptions};
pub use screen_switcher_pills::ScreenSwitcherPills;
pub use slideshow_toolbar::SlideshowToolbar;

pub use icons::{draw_icon, draw_icon_catalog_entry, draw_icon_data, Icon, IconPathData};

pub use ai_chat_composer_hit::ComposerCursor;
pub use ai_chat_hit::{AIChatHit, ChatCursorProbe, ChatResizeEdge};
pub use ai_chat_panel::{
    AIChatPlaceholder, AI_CHAT_HEIGHT, AI_CHAT_MAX_RATIO, AI_CHAT_MIN_HEIGHT, AI_CHAT_MIN_WIDTH,
    AI_CHAT_WIDTH,
};
pub use ai_chat_panel_minimized::{AI_CHAT_MINIMIZED_HEIGHT, AI_CHAT_MINIMIZED_MIN_WIDTH};
pub use ai_chat_transcript_design::{parse_design_json_nodes, DesignParseError};
pub use align_toolbar::{AlignToolbar, AlignToolbarHit, ALIGN_TOOLBAR_HEIGHT, ALIGN_TOOLBAR_WIDTH};
pub use canvas_actions::{CanvasActions, CanvasActionsLayout};
pub use chrome_hit::ChromeHit;
pub use command_palette_panel::{CommandPaletteHit, CommandPalettePanel};
pub use component_browser_panel::{ComponentBrowserHit, ComponentBrowserPanel};
pub use deck_boards::BoardChip;
pub use design_md_panel::{DesignMdHit, DesignMdPanel, DESIGN_MD_PANEL_H, DESIGN_MD_PANEL_W};
pub use editor_toast::{EditorToast, EditorToastHit};
pub use export_dialog::{ExportDialog, ExportDialogHit, ExportFormat};
pub use export_quick_menu::{ExportQuickMenu, ExportQuickMenuHit};
pub use file_pill::{FilePill, FilePillLayout, SaveState};
pub use git_panel::{GitPanel, GitPanelHit, GIT_PANEL_INSET, GIT_PANEL_WIDTH};
pub use html_import_diagnostics_panel::{HtmlImportDiagnosticsHit, HtmlImportDiagnosticsPanel};
pub use icon_picker_panel::{
    IconPickerHit, IconPickerPanel, ICONIFY_LOAD_MORE_LIMIT, ICON_PICKER_PANEL_H,
    ICON_PICKER_PANEL_W,
};
pub use import_menu::{ImportMenu, ImportMenuChoice, IMPORT_MENU_WIDTH};
pub use locale_picker::{LocalePicker, LOCALE_PICKER_WIDTH};
pub use missing_fonts_panel::{MissingFontsHit, MissingFontsPanel};
pub use prompt_center_panel::{
    PromptCenterCard, PromptCenterHit, PromptCenterPanel, PROMPT_CENTER_MIN_H, PROMPT_CENTER_MIN_W,
    PROMPT_CENTER_VIEWPORT_H_RATIO, PROMPT_CENTER_VIEWPORT_W_RATIO,
};
pub use rename_layers_panel::{RenameLayersHit, RenameLayersPanel};
pub use shape_picker::{ShapeChoice, ShapePicker, SHAPE_PICKER_WIDTH};
pub use slides_panel::{
    SlidesPanel, SlidesPanelLayout, SlidesPanelTabs, SLIDES_TAB_ROW_HEIGHT, SLIDE_THUMB_RADIUS,
};
pub use slides_panel_actions::{
    SlidesActionLabels, SlidesActionLayout, SlidesActionState, ACTION_BAR_HEIGHT,
};
pub use status_bar::{StatusBar, STATUS_BAR_HEIGHT, STATUS_BAR_WIDTH};
pub use window_strip::{paint_window_control_dots, WindowControl, WINDOW_STRIP_H};
// Re-export panel/toolbar width constants + hit enums so the host
// can size them consistently and route hits.
pub use layer_panel::{DropPosition, DropTarget, LayerPanelHit, LAYER_PANEL_WIDTH};
pub use property_panel::PROPERTY_PANEL_WIDTH;
pub use toolbar::{ToolbarAction, ToolbarHit};
pub use variables_preset_menu::{PresetMenuHit, ThemePresetMenu};

/// Stable identifier assigned by the widget host. Used by accesskit
/// (`accesskit::NodeId(WidgetId.0)`), the DOM mirror, and event routing.
///
/// `WidgetId(0)` is reserved for the root host node — see
/// [`ROOT_WIDGET_ID`]. Use [`WidgetId::new`] to construct non-root ids
/// with a debug-time check; the tuple constructor stays public so
/// `const`-context callers (e.g. test fixtures) and pattern matches keep
/// working.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WidgetId(pub u64);

/// The reserved root-host id. Phase C tree routing skips this id when
/// dispatching to widgets (the root is the implicit host frame). Made a
/// named constant so the convention is compiler-visible — see codex
/// Phase B1 review NIT-7.
pub const ROOT_WIDGET_ID: WidgetId = WidgetId(0);

impl WidgetId {
    /// Constructs a non-root `WidgetId`. In debug builds, panics if the
    /// caller tries to allocate id 0 (reserved for [`ROOT_WIDGET_ID`]);
    /// in release the value is accepted as-is so production paths are
    /// not punished for a host bug. Phase C tree routing should use this
    /// constructor for any id derived from widget allocation.
    #[inline]
    pub const fn new(id: u64) -> Self {
        debug_assert!(
            id != 0,
            "WidgetId::new(0) — id 0 is reserved for ROOT_WIDGET_ID"
        );
        Self(id)
    }
}

/// Result of a `Widget::layout` call — the absolute rectangle the widget
/// occupies in its parent frame. Phase B keeps this minimal (no taffy yet);
/// Phase C / D may extend with taffy-style intrinsic sizing once the four
/// inspector widgets shake out their layout needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutBox {
    pub rect: Rect,
}

/// Frame-scoped paint context. Holds the active `RenderBackend` so widgets
/// can issue draw calls; the `&mut dyn` indirection lets shell-native +
/// shell-web share the same widget code without monomorphising over the
/// concrete backend type.
pub struct PaintCx<'a> {
    pub backend: &'a mut dyn RenderBackend,
}

/// Layout-time context. Phase B passes the available width + the host's
/// dpi scale; later phases may add font metrics / theme tokens.
#[derive(Debug, Clone, Copy)]
pub struct LayoutCx {
    pub available_width: f32,
    pub dpi: f32,
}

/// The widget facade. Step 1b widgets are static — `paint` takes `&self`
/// and only sees the host-provided rect; mutable per-widget state lives in
/// dedicated `*State` structs (see B2). Future phases may add a `&mut self`
/// `event` method for input handling; Phase C wires DOM events in
/// shell-web and the trait surface gets extended in lockstep.
pub trait Widget {
    /// Stable identifier (assigned by the host).
    fn id(&self) -> WidgetId;

    /// Compute the widget's layout in the given context. Pure — no
    /// rendering side effects.
    fn layout(&self, cx: &LayoutCx) -> LayoutBox;

    /// Paint the widget into `rect` via `cx.backend`. The host is
    /// responsible for placing the rect; the widget only paints relative
    /// to it.
    fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect);

    /// Generate the accesskit Node for this widget. Used by both the
    /// shell-native accesskit_winit adapter (Step 1a) and the shell-web
    /// DOM mirror (Phase D). The host assigns NodeIds from `WidgetId`.
    fn access_node(&self) -> accesskit::Node;
}

/// Convenience constructor used by tests + B2 widget impls.
pub fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        origin: Point2D::new(x, y),
        size: Point2D::new(width, height),
    }
}
