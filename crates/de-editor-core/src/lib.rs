//! Design Editor editor core.
//!
//! Owns the editor's runtime state — `EditorState` — built on the
//! canonical `.de` document model (`jian_ops_schema::PenDocument`).
//! There is no second document model: the node tree, pages, variables
//! and themes all live on `PenDocument`; this crate adds only the
//! editor-only state (selection, tool, viewport, history, transient
//! UI drafts).

pub mod acp_agent_presets;
pub mod agent_indicators;
mod agent_indicators_tests;
pub mod agent_mcp_servers;
pub mod agent_permission;
mod agent_provider_wire;
pub mod agent_reveals;
pub mod agent_settings;
pub mod agent_settings_acp_connection;
pub mod agent_settings_builtin_models;
pub mod agent_settings_builtin_presets;
pub mod agent_settings_button_state;
pub mod agent_settings_connection;
pub mod align;
pub mod align_guides;
pub mod annotation_agent;
mod annotation_edit;
pub mod blank_starter;
pub mod bridge_protocol;
pub mod browser_devices;
mod browser_edit;
pub mod browser_input;
pub mod browser_input_cdp;
pub mod browser_interact;
pub mod browser_live;
pub mod browser_live_wire;

pub mod browser_stream;
pub mod button_press_state;
mod catalog_toml;
pub mod chat;
pub mod chat_activity;
pub mod chat_agent_readiness;
pub mod chat_button_state;
pub mod chat_context;
mod chat_design_apply;
pub mod chat_mentions;
mod chat_model_mutators;
pub mod chat_reply_notice;
pub mod chat_sessions;
mod chat_title;
pub mod chat_usage_label;
pub mod chrome_metrics;
pub mod clipboard;
pub mod codegen;
pub mod color_picker;
pub mod color_picker_edit;
mod color_picker_snapshot;
pub mod command;
pub mod command_apply;
mod command_apply_legacy;
pub mod command_authored_subtree;
pub mod command_batch;
pub mod command_font_replace;
pub mod command_layout_grid_prop;
pub mod command_layout_prop;
pub mod command_node;
pub mod command_node_attrs;
pub mod command_palette;
pub mod command_promote;
pub mod command_refine;
mod command_root_replace;
pub mod command_style_replace;
mod component_backing;
pub mod component_browser_state;
pub mod component_instances;
pub mod component_props;
mod component_registration;
pub mod component_set;
pub mod components;
pub mod compositing;
pub mod conversion;
pub mod copy_as;
pub mod corner_geometry;
pub mod design_md;
pub mod design_md_button_state;
pub mod document_images;
pub mod document_install;
pub mod document_version;
pub mod drag_mutators;
pub mod draw_constraints;
pub mod editor_prefs;
pub mod editor_toast;
pub mod grid_geometry;
pub mod home_mcp_setup;
pub mod home_thumbnail;
pub mod library_link;
mod library_sync;
#[cfg(test)]
mod library_sync_tests;
// Runtime-fetched product assets for the browser bundle (native embeds them).
mod document_copy;
mod document_fonts;
pub mod document_nodes;
pub mod duplicate_ids;
pub mod editor_ui_state;
pub mod export_batch;
pub mod export_dialog_state;
pub mod export_name;
pub mod export_quick_menu_state;
pub mod figma_import_state;
pub mod fill_order;
pub mod fills;
pub mod find_layers;
pub mod font_catalog;
pub mod geometry;
mod gesture_step;
pub mod git_button_state;
pub mod grouping;
pub mod history;
pub mod history_budget;
pub mod history_snapshot;
pub mod hoist_app_state;
pub mod host_drag_state;
pub mod host_drag_transitions;
pub mod host_escape_transitions;
pub mod host_image_panel_transitions;
pub mod host_keyboard_transitions;
pub mod host_preset_name_draft;
pub mod host_press_transitions;
pub mod host_settings_commit;
pub mod host_support;
mod host_support_allocator;
#[cfg(test)]
mod host_support_tests;
pub mod host_ui_transitions;
pub mod host_variables_commit;
pub mod host_variables_transitions;
pub mod host_wheel_routing;
pub mod html_import_diagnostics;
pub mod icon_path_normalize;
pub mod icon_picker_state;
pub mod id_allocator;
pub mod image_aspect;
pub mod image_crop;
pub mod image_drop;
mod image_fill_upload;
pub mod image_node_props;
pub mod image_panel_state;
pub mod ime_state;
pub mod instance_anchor;
mod instance_child_override;
pub mod instance_command;
pub mod instance_descendants;
pub mod instance_edit;
pub mod instance_error;
pub mod instance_ids;
pub mod instance_override;
pub mod instance_path;
pub mod instance_view;
pub mod interaction_edit;
#[cfg(test)]
mod interaction_fixture;
pub mod interaction_graph;
pub mod interaction_write;
pub mod measure;
pub mod memory_idle;
pub mod memory_reading;
pub mod memory_report;
pub mod mesh_lattice;
pub mod missing_fonts;
pub mod motion_edit;
pub mod motion_guard;
pub mod mutators;
pub mod nesting_depth;
pub mod node_clipboard_marker;
pub mod node_clipboard_payload;
mod node_clipboard_payload_error;
mod node_clipboard_payload_paste;
pub mod node_defaults;
pub mod node_id;
pub mod node_scale;
mod node_scale_tree;
pub mod overlay_action;
pub mod overlay_edit;
pub mod padding_shorthand;
pub mod page_mutators;
pub mod path_bounds;
pub mod path_edit;
pub mod path_ops;
pub mod pen;
pub mod pen_node_ext;
pub mod pencil;
pub mod pencil_fit;
pub mod pixel_grid;
pub mod preview_screen_set;
pub mod preview_slideshow;
pub mod process_memory;
pub mod prompt_center_catalog;
pub mod prompt_center_keyboard;
pub mod property_edit_mutators;
pub mod property_panel_state;
pub mod ref_resolve;
mod ref_scroll_targets;
pub mod release_notes;
pub mod rename;
pub mod rename_layers;
pub mod render_backend;
pub mod repeated_structures;
pub mod request_snapshot;
pub mod request_snapshot_pages;
pub mod root_diff;
pub mod root_placement;
pub mod route_rename;
pub mod scale_error;
pub mod scene_template_append;
pub mod scene_template_catalog;
pub mod scene_template_keyboard;
pub mod scene_template_palette;
pub mod scene_template_prompt;
pub mod scene_vars;
pub mod screen_marker_edit;
mod script_edit;
pub mod script_inputs;
pub mod script_regen;
pub mod selection;
pub mod selection_flip;
pub mod selection_resolve;
pub mod selection_scale;
pub mod shader_check;
pub mod shader_edit;
pub mod shader_effects;
pub mod shader_images;
pub mod shader_presets;
pub mod shader_source_editor;
pub mod shader_textures;
pub mod shader_uniform_specs;
pub mod shared_state;
pub mod slide_transition;
pub mod spare_copy;
pub mod star_shape;
pub mod state;
pub mod statusbar_state;
pub mod svg_import;
pub mod svg_paste;
pub mod svg_path_bounds;
mod svg_path_data;
pub mod sync_gate;
pub mod transition_edit;
pub mod user_scene_templates;
pub mod version_order;
pub mod video_node_props;

/// Tight source-coordinate bounds for an SVG path-data string.
pub fn svg_path_data_bounds(d: &str) -> Option<(f32, f32, f32, f32)> {
    let bounds = svg_path_data::svg_path_bounds(d)?;
    Some((
        bounds.x as f32,
        bounds.y as f32,
        bounds.w as f32,
        bounds.h as f32,
    ))
}
pub mod chrome_button_state;
pub mod kit_master;
mod kit_master_set;
pub mod kit_sets;
pub mod pencil_pressure;
pub mod stroke_geometry;
pub mod text_defaults;
pub mod text_edit;
pub mod text_input_focus;
pub mod text_script;
mod text_script_tests;
pub mod text_wrap;
pub mod theme_presets;
pub mod tool;
pub mod toolbar_state;
pub mod ui_draft;
pub mod uikit;
mod uikit_allocator;
pub mod uikit_io;
pub mod uikit_shadcn;
pub mod variables;
pub mod variables_panel_state;
pub mod variables_resolve;
pub mod vector_edit;
pub mod viewport;
pub mod walkers;
pub mod workers;
mod write_run;
pub mod write_scope;

#[cfg(test)]
mod command_allocator_tests;
#[cfg(test)]
mod command_app_state_tests;
#[cfg(test)]
mod command_attr_tests;
#[cfg(test)]
mod command_authored_subtree_tests;
#[cfg(test)]
mod command_batch_cap_tests;
#[cfg(test)]
mod command_batch_page_tests;
#[cfg(test)]
mod command_batch_tests;
#[cfg(test)]
mod command_boolean_tests;
#[cfg(test)]
mod command_component_tests;
#[cfg(test)]
mod command_delete_tests;
#[cfg(test)]
mod command_insert_tests;
#[cfg(test)]
mod command_promote_tests;
#[cfg(test)]
mod command_refine_tests;
#[cfg(test)]
mod command_reparent_tests;
#[cfg(test)]
mod command_replace_tests;
#[cfg(test)]
mod command_stroke_tests;
#[cfg(test)]
mod command_style_replace_tests;
#[cfg(test)]
mod command_subtree_tests;
#[cfg(test)]
mod command_tests;
#[cfg(test)]
mod command_update_tests;
#[cfg(test)]
mod command_widget_tests;
#[cfg(test)]
mod component_instances_tests;
#[cfg(test)]
mod conversion_tests;
#[cfg(test)]
mod dirty_tests;
#[cfg(test)]
mod document_install_tests;
#[cfg(test)]
#[cfg(test)]
mod fills_tests;
#[cfg(test)]
mod history_bench_tests;
#[cfg(test)]
mod history_snapshot_tests;
#[cfg(test)]
#[path = "icon_path_normalize_tests.rs"]
mod icon_path_normalize_tests;
#[cfg(test)]
mod kit_master_set_tests;
#[cfg(test)]
mod kit_master_tests;
#[cfg(test)]
mod prompt_center_catalog_tests;
#[cfg(test)]
mod property_task9_tests;
#[cfg(test)]
mod svg_import_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests_agent_settings;
#[cfg(test)]
mod tests_agent_settings_draft;
#[cfg(test)]
mod tests_agent_settings_model_catalog;
#[cfg(test)]
mod tests_drag_mutators;
#[cfg(test)]
mod tests_geometry;
#[cfg(test)]
mod tests_mutators;
#[cfg(test)]
mod tests_pages;
#[cfg(test)]
mod translate_equivalence_tests;

pub use acp_agent_presets::{
    acp_agent_preset, matches_preset_transport, AcpAgentPreset, AcpPresetAvailability,
    ACP_AGENT_PRESETS,
};
pub use agent_settings::{
    normalize_builtin_models, AcpAgentConfig, AcpAgentConnectOutcome, AcpAgentConnectPhase,
    AcpAgentConnectRequest, AcpAgentConnection, AcpAgentField, AcpConnectionType, AgentSettings,
    AgentSettingsDrag, AgentSettingsTab, AgentsEntry, BuiltinAgentConfig, BuiltinAgentField,
    BuiltinAgentKind, BuiltinModelCatalog, BuiltinModelCatalogPhase,
    BuiltinModelCatalogRefreshOutcome, BuiltinModelCatalogRefreshRequest,
    BuiltinModelCatalogTarget, BuiltinModelOption, ImageGenField, ImageGenProfile,
    ImageGenProvider, ImageSearchField, ImageTestStatus, McpCli, McpServer, ProviderConnectOutcome,
    ProviderConnectPhase, ProviderConnection, SettingsFocus, MAX_BUILTIN_AGENT_MODELS,
    MAX_BUILTIN_MODEL_CHARS,
};
pub use agent_settings_builtin_presets::{
    builtin_agent_preset, infer_builtin_agent_preset, normalize_builtin_agent_preset,
    BuiltinAgentPreset, BuiltinAgentPresetKey, BUILTIN_AGENT_PRESETS,
};
pub use agent_settings_button_state::AgentSettingsButton;
pub use agent_settings_connection::{
    local_daemon_origin, local_mcp_url, missing_models_connect_error, DEFAULT_LOCAL_DAEMON_ORIGIN,
    DEFAULT_MCP_PORT,
};
pub use align::AlignAction;
pub use button_press_state::ButtonPressTarget;
pub use chat::{
    AgentProvider, ChatAnchor, ChatImage, ChatMessage, ChatRole, ChatState, ChatToolCall,
    LaunchRoute, ModelEntry,
};
pub use chat_activity::{ChatActivity, ChatActivityStatus, ChatCompletion, PendingSubtaskRetry};
pub use chat_button_state::{ChatFooterButton, ChatHeaderButton};
pub use chat_sessions::{adjust_running_tab_after_close, ChatSessions};
pub use chrome_button_state::ChromeButton;
pub use color_picker::{hsv_to_rgb, parse_hex_alpha, parse_hex_rgb, rgb_to_hex, rgb_to_hsv};
pub use command::{
    BatchInsertItem, EditorCommand, EffectField, LayoutPropValue, NodeFlag, StrokeSide,
    StylePropValue, StylePropertyReplacement, VariableScalarPayload, VideoPlaybackField,
};
pub use command_node_attrs::{WidgetNumberField, WidgetTextField};
pub use command_promote::PromoteResult;
pub use command_style_replace::StyleReplaceError;
pub use component_browser_state::ComponentBrowserButton;
pub use component_instances::parse_descendants;
pub use component_props::{ComponentPropertyCommand, PropertyUpsert, PropsContext, PropsError};
pub use components::{Component, ComponentLibrary, ComponentOption};
pub use compositing::{fill_blend_mode_at, node_blend_mode, node_mask_type};
pub use design_md::{extract_design_md_from_document, generate_design_md, parse_design_md};
pub use design_md_button_state::DesignMdButton;
pub use document_install::{DocumentInstallError, PreparedDocument};
pub use editor_ui_state::home::{
    clamp_recent_page, recent_page_count, recent_page_range, HOME_COPIED_MS, HOME_RECENT_MAX,
};
pub use editor_ui_state::workspace::{
    WorkspaceHit, WorkspacePhase, WorkspaceState, WorkspaceView, WORKSPACE_DECK_STRIP_H,
    WORKSPACE_ENTER_MS, WORKSPACE_HEADER_H, WORKSPACE_TOOLBAR_H,
};
pub use editor_ui_state::{
    AssetCenterTab, BooleanOp, CloneField, CloneFormState, CommitDiffPatch, CommitDiffSummary,
    CommitDiffView, CompositingPickerTarget, CustomPrompt, DesignMdPanelState, DesignMdRequest,
    EditorUiState, EmbedHost, EntrySurface, ExportFormat, FileAction, FillType, FlexLayout,
    FontPickerPurpose, GitBranchPickerMode, GitCandidateFile, GitCommitSummary, GitDiffTarget,
    GitDiffView, GitFileEntry, GitOverflowView, GitPanelAction, GitPanelState, HomeCopyTarget,
    HomeFamily, HomeHit, HomeSize, HomeState, HomeTemplate, ImageAdjustmentField, ImageFillMode,
    LayerContextMenuState, LeftPanelTab, Locale, MergeConflictRow, MergeResolveFile,
    MergeResolveState, MissingFontSurface, PaddingEditMode, PageRenameState, PencilCursorStyle,
    PencilSmoothing, PreviewDeviceKind, PromptCenterFocus, PromptCenterState, PromptFilter,
    PropertyTab, RecentFile, RecentView, SceneFilter, SceneTemplateCenterState, SceneTemplateFocus,
    SizeToggleState, SlidesDrag, SlidesPanelState, SlidesPanelTarget, StyleImportState, TaskDraft,
    ThemeMode, UpdateAction, UpdateFailure, UpdateModalButton, UpdateModalState, UpdatePhase,
    UpdateStatus, VariableRowFocus, LAYER_PANEL_MAX_WIDTH, LAYER_PANEL_MIN_WIDTH,
};
pub use export_dialog_state::ExportDialogButton;
pub use export_quick_menu_state::ExportQuickRow;
pub use figma_import_state::{FigmaImportButton, FigmaImportPage, FigmaImportSelection};
pub use fill_order::move_fill;
pub use fills::{
    first_fill_type, first_image_fill_summary, first_solid_fill_hex, first_solid_fill_opacity,
    first_solid_stroke_hex, node_effects, ImageFillSummary,
};
pub use geometry::{
    aggregate_bounds, is_sized_by_layers, own_bounds, union_aggregate_bounds, DocRect,
};
pub use gesture_step::HistoryStep;
pub use git_button_state::GitButton;
pub use history::{EditorSnapshot, History, HISTORY_CAP};
pub use history_snapshot::{share_nodes, SharedComponents, SharedDoc};
pub use hoist_app_state::{hoist_app_state, UNPLANNED_APP_STATE_IDX};
pub use icon_picker_state::{IconPickerRemoteIcon, IconPickerRemoteState, IconifyLoadMoreRequest};
pub use id_allocator::{
    collect_document_ids, next_sequential_counter, DocumentIdAllocator, IdAllocError, IdAllocator,
    SequentialIdAllocator,
};
pub use image_aspect::aspect_matched_height;
pub use image_crop::{
    image_fill_body_is_crop, primary_image_fill_is_crop_editable, primary_image_fill_transform,
    translate_primary_image_crop,
};
pub use image_node_props::image_node_summary;
pub use instance_anchor::{DescendantTarget, InstanceDescendant};
pub use instance_command::InstanceCommand;
pub use instance_edit::InstanceEdit;
pub use instance_error::InstanceError;
pub use instance_override::{
    apply_instance_override, resolve_instance_display_node,
    resolve_instance_display_node_for_anchor, split_instance_child_anchor, InstanceWriteScope,
    INSTANCE_DIRECT_PROPS,
};
pub use instance_view::{InstanceUse, InstanceView, OverrideTarget};
pub use interaction_write::InteractionCommand;
pub use jian_ops_schema::node::MaskType;
pub use jian_ops_schema::style::BlendMode;
pub use jian_ops_schema::{DesignMdColor, DesignMdSpec, DesignMdTypography, PenDocument};
pub use library_link::{
    LibraryCommand, LibraryContent, LibraryLink, LibraryLinks, LibraryPanelAction, LibraryRequest,
    LibraryStatus, LinkedLibrary,
};
pub use mesh_lattice::{MeshAxis, MeshLatticeEdit};
pub use mutators::EditorStateInvariant;
pub use node_defaults::{
    default_leaf_node_size, widget_default_size, DEFAULT_LEAF_NODE_SIZE, DEFAULT_TEXT_NODE_HEIGHT,
    DEFAULT_TEXT_NODE_WIDTH,
};
pub use node_id::NodeId;
pub use node_scale::{ScaleNote, ScaleReport, VariableMode};
pub use pen_node_ext::PenNodeExt;
pub use render_backend::*;
pub use scale_error::ScaleError;
pub use selection::SelectionState;
pub use selection_flip::{flip_selection, FlipAxis};
pub use selection_scale::{scale_with_history, ScaleAnchor, ScaleRequest, ScaleTarget};
pub use shader_check::ShaderCheck;
pub use shader_edit::{ShaderProgram, ShaderTarget};
pub use shader_presets::ShaderPreset;
pub use shader_uniform_specs::{ShaderUniformSpec, UniformKind};
pub use state::EditorState;
pub use statusbar_state::StatusBarButton;
pub use theme_presets::ThemePreset;
pub use tool::Tool;
pub use toolbar_state::{ToolSlot, ToolSlots, ToolbarAction, ToolbarHover};
pub use ui_draft::{
    ColorPickerDrag, ColorPickerState, ColorTarget, LayerContextTarget, LayerRenameState,
    PathAnchorMenuState, PropertyFocus, UiDraftState, VariableUiState,
};
pub use uikit::{builtin_kits, ComponentCategory, KitComponent, UIKit};
pub use uikit_io::KitIoRequest;
pub use variables_panel_state::VariablesPanelButton;
pub use viewport::Viewport;
pub use walkers::ReorderDirection;
