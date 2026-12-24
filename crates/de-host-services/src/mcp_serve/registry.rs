//! Per-request MCP tool-registry construction.
//!
//! Each snapshot detaches the tool from the borrowed editor state before the
//! caller applies a command. A direct tool call narrows construction to that
//! tool; discovery builds the complete registry.

use super::*;

/// `save_target` is the requested call's `filePath`, which a
/// `save_document` snapshot needs to write its library links relative to.
/// `narrowed_read`: the call runs on a narrowed live snapshot (#456), so
/// `execute` renders and exports only when its script writes nothing.
pub(super) fn rebuild_registry(
    doc: &SharedState,
    requested_tool: Option<&str>,
    save_target: Option<&str>,
    narrowed_read: bool,
) -> ToolRegistry {
    let mut r = ToolRegistry::default();

    macro_rules! register_tool {
        ($name:literal, $tool:expr) => {
            if should_register(requested_tool, $name) {
                r.register(Box::new($tool));
            }
        };
    }

    // Kit tools are named `insert_<component>`; skip walking the kits for
    // any direct call outside that namespace.
    if requested_tool
        .map(|name| name.starts_with(de_mcp::element_tools::ELEMENT_TOOL_PREFIX))
        .unwrap_or(true)
    {
        for tool in de_mcp::element_tools::insert_kit_component_tools(doc) {
            if should_register(requested_tool, tool.name()) {
                r.register(Box::new(tool));
            }
        }
    }
    register_tool!("open_document", open_document_snapshot(doc));
    register_tool!("save_document", save_document_snapshot_to(doc, save_target));
    register_tool!("get_document_info", document_info_snapshot(doc));
    register_tool!("get_selection", selection_snapshot(doc));
    register_tool!("get_node", get_node_snapshot(doc));
    register_tool!("list_pages", list_pages_snapshot(doc));
    register_tool!("list_variables", list_variables_snapshot(doc));
    register_tool!("get_variables", get_variables_snapshot(doc));
    register_tool!("upsert_variables", upsert_variables_snapshot());
    register_tool!("upsert_component", upsert_component_snapshot());
    register_tool!("upsert_screen", upsert_screen_snapshot());
    register_tool!("conversion_status", conversion_status_snapshot(doc));
    register_tool!("lint_document", lint_document_snapshot(doc));
    register_tool!(
        "repair_duplicate_ids",
        de_mcp::repair_duplicate_ids_snapshot(doc)
    );
    register_tool!("rename_layers", de_mcp::rename_layers_snapshot(doc));
    register_tool!("find_nodes", de_mcp::find_nodes_shared(doc.clone()));
    register_tool!("save_theme_preset", save_theme_preset_snapshot(doc));
    register_tool!("load_theme_preset", load_theme_preset_snapshot());
    register_tool!("list_theme_presets", list_theme_presets_snapshot());
    register_tool!("get_design_md", get_design_md_snapshot(doc));
    register_tool!(
        "get_design_agent_prompt",
        get_design_agent_prompt_snapshot()
    );
    register_tool!("set_design_md", set_design_md_snapshot(doc));
    register_tool!("export_design_md", export_design_md_snapshot(doc));
    register_tool!("get_style_guide_tags", get_style_guide_tags_snapshot());
    register_tool!("get_style_guide", get_style_guide_snapshot());
    register_tool!("list_style_guides", list_style_guides_snapshot());
    register_tool!("get_guidelines", get_guidelines_snapshot());
    // Phase 0: always register spawn_agents (validates + returns request result).
    // Actual parallel execution is deferred to Phase 3 (Task 3.1).
    register_tool!("spawn_agents", spawn_agents_snapshot());
    register_tool!(
        "ToolSearch",
        tool_search_snapshot(super::tools_list::mcp_tool_schemas())
    );
    register_tool!("get_screenshot", get_screenshot_snapshot(doc));
    register_tool!("capture_preview", capture_preview_snapshot(doc));
    register_tool!("set_screen", de_mcp::set_screen_snapshot(doc));
    register_tool!("set_interaction", de_mcp::set_interaction_snapshot(doc));
    register_tool!(
        "remove_interaction",
        de_mcp::remove_interaction_snapshot(doc)
    );
    register_tool!("list_interactions", de_mcp::list_interactions_snapshot(doc));
    register_tool!("browser", browser_tool_snapshot(doc));
    register_tool!("export_item", export_item_snapshot(doc));
    register_tool!("export_nodes", export_nodes_snapshot(doc));
    register_tool!("export_deck", export_deck_shared(doc.clone()));
    register_tool!("export_frames", export_frames_shared(doc.clone()));
    register_tool!("get_export_status", export_job_tools::GetExportStatus);
    register_tool!("get_deck_boards", get_deck_boards_snapshot(doc));
    register_tool!("list_scene_templates", list_scene_templates_snapshot());
    register_tool!("use_scene_template", use_scene_template_snapshot());
    register_tool!("get_active_theme", get_active_theme_snapshot(doc));
    register_tool!("list_components", list_components_snapshot(doc));
    register_tool!("list_ui_kits", list_ui_kits_snapshot(doc));
    register_tool!("list_libraries", list_libraries_snapshot(doc));
    register_tool!("add_library", add_library_snapshot(doc));
    register_tool!("remove_library", remove_library_snapshot(doc));
    register_tool!("get_component", get_component_snapshot(doc));
    register_tool!(
        "execute",
        execute_tool::execute_shared(doc.clone(), narrowed_read)
    );
    register_tool!("batch_get", de_mcp::batch_get_shared(doc.clone()));
    register_tool!("read_nodes", de_mcp::read_nodes_shared(doc.clone()));
    register_tool!("codegen_export", codegen_export_snapshot(doc));
    // pen.dev's name for the HTML export (#392); listed with the aliases.
    register_tool!("export_html", de_mcp::export_html_snapshot(doc));
    register_tool!("codegen_plan", codegen_plan_snapshot(doc));
    register_tool!("codegen_submit_chunk", codegen_submit_chunk_snapshot());
    register_tool!("codegen_assemble", codegen_assemble_snapshot());
    register_tool!("codegen_clean", codegen_clean_snapshot());
    register_tool!(
        "search_all_unique_properties",
        search_all_unique_properties_snapshot(doc)
    );
    register_tool!(
        "replace_all_matching_properties",
        replace_all_matching_properties_snapshot(doc)
    );
    register_tool!(
        "snapshot_layout",
        de_mcp::snapshot_layout_shared(doc.clone())
    );
    register_tool!(
        "find_empty_space",
        de_mcp::find_empty_space_shared(doc.clone())
    );
    register_tool!("get_canvas_bounds", get_canvas_bounds_snapshot(doc));
    register_tool!("find_node_by_name", find_node_by_name_snapshot(doc));
    register_tool!("get_node_parent", get_node_parent_snapshot(doc));
    register_tool!("get_node_children", get_node_children_snapshot(doc));
    register_tool!("count_nodes", count_nodes_snapshot(doc));
    register_tool!("list_node_kinds", list_node_kinds_snapshot(doc));
    register_tool!("get_history_depth", get_history_depth_snapshot(doc));
    register_tool!("get_viewport", get_viewport_snapshot(doc));
    register_tool!("get_selection_set", get_selection_set_snapshot(doc));
    register_tool!("get_editor_state", get_editor_state_snapshot(doc));
    register_tool!("get_design_quality", get_design_quality_snapshot(doc));
    register_tool!("load_fonts", load_fonts_snapshot());
    // `boolean_op` and the path operations (#388) share one snapshot,
    // so the layout runs once however many of them register.
    let path_tools = boolean_op_tool::PathTool::NAMES;
    if path_tools
        .iter()
        .any(|(name, _)| should_register(requested_tool, name))
    {
        let snap = boolean_op_tool::PathOpSnapshot::of(doc);
        for (name, tool) in path_tools {
            if should_register(requested_tool, name) {
                r.register(Box::new(boolean_op_tool::PathOpTool::new(
                    snap.clone(),
                    tool,
                )));
            }
        }
    }
    // The Scale tool's twin (#394): resolves bounds on the layout scene.
    register_tool!("scale_nodes", scale_nodes_tool::scale_nodes_snapshot(doc));
    #[cfg(feature = "mcp-debug-tools")]
    if debug_tools_enabled() {
        register_tool!(
            "debug_validation_report",
            debug_validation_report_snapshot(doc)
        );
        register_tool!("debug_logs_tail", debug_logs_tail_snapshot());
        register_tool!("debug_screenshot", debug_screenshot_snapshot());
        register_tool!(
            "debug_memory_report",
            de_mcp::debug_memory_report_snapshot(doc)
        );
    }
    register_tool!("clear_selection", clear_selection_snapshot());
    register_tool!("set_selection", set_selection_snapshot());
    register_tool!("set_viewport", set_viewport_snapshot());
    register_tool!("set_node_hidden", set_node_hidden_snapshot());
    register_tool!(
        "set_slide_transition",
        de_mcp::slide_transition_tool::set_slide_transition_snapshot(doc)
    );
    register_tool!("set_node_locked", set_node_locked_snapshot());
    register_tool!("set_node_collapsed", set_node_collapsed_snapshot());
    register_tool!("set_active_tool", set_active_tool_snapshot());
    register_tool!("undo", undo_snapshot());
    register_tool!("redo", redo_snapshot());
    register_tool!("duplicate_selected", duplicate_selected_snapshot());
    register_tool!("delete_selected", delete_selected_snapshot());
    register_tool!("nudge_selected", nudge_selected_snapshot());
    register_tool!("group_selected", group_selected_snapshot());
    register_tool!("ungroup_selected", ungroup_selected_snapshot());
    register_tool!("reorder_selected", reorder_selected_snapshot());
    register_tool!("set_node_rotation", set_node_rotation_snapshot());
    register_tool!("set_node_text", set_node_text_snapshot());
    register_tool!(
        "set_node_corner_radius",
        set_node_corner_radius_snapshot(doc)
    );
    register_tool!("set_node_font_size", set_node_font_size_snapshot());
    register_tool!("set_node_font_weight", set_node_font_weight_snapshot());
    register_tool!("set_node_stroke_hex", set_node_stroke_hex_snapshot());
    register_tool!("set_node_stroke_width", set_node_stroke_width_snapshot());
    register_tool!(
        "set_node_stroke_side_width",
        set_node_stroke_side_width_snapshot()
    );
    register_tool!("set_node_stroke_style", set_node_stroke_style_for(doc));
    register_tool!("set_shader_uniform", set_shader_uniform_snapshot());
    register_tool!("set_shader_source", set_shader_source_snapshot());
    register_tool!("align_selected", align_selected_snapshot());
    register_tool!("set_node_fill_hex", set_node_fill_hex_snapshot());
    register_tool!("set_node_flip", set_node_flip_snapshot());
    register_tool!("set_ellipse_arc", set_ellipse_arc_snapshot());
    register_tool!("add_node_effect", add_node_effect_snapshot());
    register_tool!("remove_node_effect", remove_node_effect_snapshot());
    register_tool!("set_node_name", set_node_name_snapshot());
    register_tool!("set_selection_set", set_selection_set_snapshot());
    register_tool!("toggle_node_selection", toggle_node_selection_snapshot());
    register_tool!(
        "cycle_active_axis_value",
        cycle_active_axis_value_snapshot(doc)
    );
    register_tool!("copy_selected", copy_selected_snapshot());
    register_tool!("cut_selected", cut_selected_snapshot());
    register_tool!("paste_clipboard", paste_clipboard_snapshot());
    register_tool!("set_variable_color", set_variable_color_snapshot(doc));
    register_tool!("set_active_axis_value", set_active_axis_value_snapshot(doc));
    register_tool!("insert_node", de_mcp::insert_node_snapshot_for(doc));
    register_tool!("import_svg", import_svg_snapshot());
    register_tool!("import_html", import_html_snapshot());
    register_tool!("import_pen_dev", import_pen_dev_snapshot(doc));
    register_tool!("import_pptx", import_pptx_snapshot(doc));
    register_tool!("import_html_url", import_html_url_snapshot());
    register_tool!("import_web_snapshot", import_web_snapshot_tool());
    register_tool!("update_node", de_mcp::update_node_snapshot_for(doc));
    register_tool!("delete_node", delete_node_snapshot());
    register_tool!("move_node", move_node_snapshot());
    register_tool!("copy_node", copy_node_snapshot());
    register_tool!("replace_node", replace_node_snapshot());
    register_tool!(
        "batch_design",
        de_mcp::batch_design_shared(doc.clone()).with_overlap_warnings()
    );
    register_tool!("get_design_prompt", get_design_prompt_snapshot(doc));
    register_tool!("design_skeleton", design_skeleton_snapshot());
    register_tool!("design_content", design_content_snapshot());
    register_tool!("design_refine", design_refine_snapshot(doc));
    register_tool!("finalize_design", finalize_design_snapshot(doc));
    register_tool!("enrich_images", enrich_images_snapshot(doc));
    register_tool!("generate", generate_snapshot(doc));
    register_tool!("get_generation_status", generation_status_snapshot());
    register_tool!("run_design_agent", run_design_agent_snapshot(doc));
    register_tool!("set_variable_number", set_variable_number_snapshot(doc));
    register_tool!("set_variable_string", set_variable_string_snapshot(doc));
    register_tool!("set_variable_boolean", set_variable_boolean_snapshot(doc));
    register_tool!("set_variables", set_variables_snapshot());
    register_tool!("set_themes", set_themes_snapshot());
    register_tool!("apply_design_system", apply_design_system_snapshot());
    register_tool!("create_variable", create_variable_snapshot(doc));
    register_tool!("delete_variable", delete_variable_snapshot(doc));
    register_tool!("rename_variable", rename_variable_snapshot(doc));
    register_tool!("instantiate_component", instantiate_component_snapshot(doc));
    register_tool!("detach_instance", de_mcp::detach_instance_snapshot(doc));
    register_tool!("swap_instance", de_mcp::swap_instance_snapshot(doc));
    register_tool!("list_instances", de_mcp::list_instances_snapshot(doc));
    register_tool!(
        "find_repeated_structures",
        de_mcp::find_repeated_structures_snapshot(doc)
    );
    register_tool!(
        "convert_to_instances",
        de_mcp::convert_to_instances_snapshot(doc)
    );
    register_tool!(
        "upsert_component_property",
        de_mcp::upsert_component_property_snapshot(doc)
    );
    register_tool!(
        "remove_component_property",
        de_mcp::remove_component_property_snapshot(doc)
    );
    for name in de_mcp::SET_TOOL_NAMES {
        if should_register(requested_tool, name) {
            r.register(Box::new(de_mcp::component_set_tool_snapshot(doc, name)));
        }
    }
    register_tool!("create_component", create_component_snapshot());
    register_tool!("delete_component", delete_component_snapshot());
    register_tool!("rename_component", rename_component_snapshot());
    register_tool!("set_active_page", set_active_page_snapshot());
    register_tool!("add_page", add_page_snapshot());
    register_tool!("rename_page", rename_page_snapshot(doc));
    register_tool!("delete_page", delete_page_snapshot(doc));
    register_tool!("remove_page", remove_page_snapshot(doc));
    register_tool!("duplicate_page", duplicate_page_snapshot(doc));
    register_tool!("reorder_page", reorder_page_snapshot(doc));
    r
}

fn should_register(requested_tool: Option<&str>, tool_name: &str) -> bool {
    requested_tool
        .map(|requested| requested == tool_name)
        .unwrap_or(true)
}
