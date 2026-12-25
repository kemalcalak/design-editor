//! `PropertyPanel` construction — selection resolution, snapshot
//! extraction wiring, and the `EditorState` → panel-field copy.
//!
//! Split out of `property_panel.rs` to keep both files under the
//! design-editor 800-line cap.

use super::{NodeSnapshot, PropertyPanel};
use crate::layout_scene::SceneStroke;
use crate::widgets::editor_state_ext::theme_for;
use crate::widgets::property_panel_sections as sections;
use crate::widgets::property_panel_snapshot::color_from_hex;
use crate::widgets::WidgetId;
use de_editor_core::interaction_edit::InteractionMenuTarget;
use de_editor_core::pen_node_ext::PenNodeExt;
use de_editor_core::EditorState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorVariableOption {
    pub name: String,
    pub resolved_hex: Option<String>,
}

fn color_variable_options(state: &EditorState) -> Vec<ColorVariableOption> {
    let Some(vars) = state.doc.variables.as_ref() else {
        return Vec::new();
    };
    vars.iter()
        .filter(|(_, def)| matches!(def.kind, jian_ops_schema::variable::VariableKind::Color))
        .map(|(name, _)| ColorVariableOption {
            name: name.clone(),
            resolved_hex: state.resolve_color_variable_hex(name),
        })
        .collect()
}

fn apply_resolved_variable_colors(
    state: &EditorState,
    node: &jian_ops_schema::node::PenNode,
    snapshot: &mut NodeSnapshot,
    fill_ref: Option<&str>,
    stroke_ref: Option<&str>,
) {
    if let Some(color) = fill_ref
        .and_then(|name| state.resolve_color_variable_hex(name))
        .and_then(|hex| color_from_hex(&hex))
    {
        snapshot.fill = Some(color);
        // The colour-variable subsystem keys off the primary fill, so
        // mirror the binding onto `fills[0]` for the Fill section's
        // first row (it paints the `$name` chip + variable button).
        if let Some(first) = snapshot.fills.first_mut() {
            first.color = color;
            first.variable_ref = fill_ref.map(str::to_string);
        }
    }
    if let Some(color) = stroke_ref
        .and_then(|name| state.resolve_color_variable_hex(name))
        .and_then(|hex| color_from_hex(&hex))
    {
        let width = de_editor_core::fills::node_stroke_width(node).unwrap_or(1.0) as f32;
        snapshot.stroke = Some(SceneStroke {
            color,
            width,
            sides: crate::widgets::property_panel_snapshot::stroke_sides_for_scene(node),
            align: crate::widgets::property_panel_snapshot::stroke_align_for_scene(node),
            style: Default::default(),
        });
    }
}

impl PropertyPanel {
    /// Conditional builder — returns `Some` only when the editor
    /// has an active selection. Mirrors TS `{hasSelection && ...}`.
    pub fn for_selection(state: &EditorState) -> Option<Self> {
        Self::for_selection_at(state, 0)
    }

    /// Build the panel and replace a single selection's displayed W/H with
    /// its layout-resolved canvas size. This matters for Fill/Hug nodes: the
    /// canonical node stores a sizing keyword, while the inspector must show
    /// the concrete size the user is about to freeze by typing a number.
    pub fn for_selection_with_scene(
        state: &EditorState,
        scene: &crate::layout_scene::LayoutScene,
    ) -> Option<Self> {
        Self::for_selection_at_with_scene(state, scene, 0)
    }

    /// Clocked variant of [`Self::for_selection_with_scene`].
    pub fn for_selection_at_with_scene(
        state: &EditorState,
        scene: &crate::layout_scene::LayoutScene,
        now_ms: u64,
    ) -> Option<Self> {
        let mut panel = Self::for_selection_at(state, now_ms)?;
        if let Some(scale) = panel.snapshot.scale.as_mut() {
            scale.refine(state, scene);
        }
        if !panel.page_only && state.selection_count() == 1 {
            if let Some(node) = scene
                .active_page()
                .and_then(|page| page.find(state.selection.anchor.as_str()))
            {
                let bounds = node.aggregate_bounds();
                if bounds.size.x.is_finite() && bounds.size.x >= 0.0 {
                    panel.snapshot.width = bounds.size.x.round() as i32;
                }
                if bounds.size.y.is_finite() && bounds.size.y >= 0.0 {
                    panel.snapshot.height = bounds.size.y.round() as i32;
                }
            }
        }
        Some(panel)
    }

    /// Same as [`for_selection`] but threads the host's monotonic
    /// millisecond clock through so the focused-input caret can
    /// blink off the same animation timer as the chat input.
    pub fn for_selection_at(state: &EditorState, now_ms: u64) -> Option<Self> {
        if let Some(panel) = Self::for_selection_nodes(state, now_ms) {
            return Some(panel);
        }
        // The Code tab is selection-independent: the TS code-panel falls
        // back to the active page's children, so the panel must stay
        // alive (and the tab reachable) with an empty / unresolvable
        // selection. The Code body never reads the snapshot, so a
        // neutral placeholder suffices.
        if state.editor_ui.property_tab == de_editor_core::PropertyTab::Code {
            return Some(Self::build_from_snapshot(
                state,
                NodeSnapshot::empty_for_code_tab(),
                de_editor_core::FillType::Solid,
                now_ms,
                false,
                None,
                None,
            ));
        }
        None
    }

    /// Selection-driven panel builder — `None` when no selected id
    /// resolves to a live node (the pre-Code-tab `for_selection_at`).
    fn for_selection_nodes(state: &EditorState, now_ms: u64) -> Option<Self> {
        if state.selection_count() == 1 {
            let authored_node = state.selected_node();
            let authored_ref_target = match authored_node {
                Some(jian_ops_schema::node::PenNode::Ref(reference)) => {
                    Some(reference.target.clone())
                }
                _ => None,
            };
            // An INSTANCE (`Ref`) selection resolves into its merged
            // display node — component base → descendants[target]
            // overrides → instance props. A virtual child resolves to
            // the effective component child plus descendants[childId].
            // A dangling Ref falls back to the raw node.
            let display = match authored_node {
                Some(node) => de_editor_core::resolve_instance_display_node(&state.doc, node),
                None => de_editor_core::resolve_instance_display_node_for_anchor(
                    &state.doc,
                    &state.selection.anchor,
                ),
            };
            let is_instance = matches!(authored_node, Some(jian_ops_schema::node::PenNode::Ref(_)));
            let mut display_node = display.or_else(|| authored_node.cloned())?;
            // Show variable-bound fields with the variable's current value.
            let theme = de_editor_core::variables_resolve::node_theme(
                &state.doc,
                state.active_children(),
                state.selection.anchor.as_str(),
                &state.ui.variables.active_theme,
            );
            de_editor_core::variables_resolve::apply_variable_bindings(
                &mut display_node,
                state.doc.variables.as_ref(),
                &theme,
            );
            let node = &display_node;
            let fill_type = de_editor_core::first_fill_type(node);
            let variable_name = |raw: Option<&str>| {
                raw.and_then(|value| value.strip_prefix('$'))
                    .filter(|name| !name.is_empty())
                    .map(str::to_string)
            };
            let fill_ref = variable_name(de_editor_core::first_solid_fill_hex(node));
            let stroke_ref = variable_name(de_editor_core::first_solid_stroke_hex(node));
            // Only a page-root child's `screen` marker is ever
            // meaningful (`wire_screen_navigation`'s contract) — check
            // the AUTHORED selection anchor, not the resolved instance
            // display node, against the active page's top-level ids.
            let is_top_level = state
                .active_children()
                .iter()
                .any(|n| n.id_str() == state.selection.anchor.as_str());
            let mut snapshot = NodeSnapshot::from_node(node, is_top_level);
            snapshot.script = crate::widgets::property_panel_script::script_summary(node, state);
            snapshot.path_ops =
                crate::widgets::property_panel_path_ops::PathOpsButtons::for_node(node);
            if let Some((px, py)) = state.vector_selection_origin() {
                snapshot.x = px.round() as i32;
                snapshot.y = py.round() as i32;
                snapshot.vector_points = Some(
                    state
                        .vector_selection_point_type()
                        .map(|t| t != jian_ops_schema::node::PenPathPointType::Corner),
                );
            }
            if let Some(browser) = snapshot.browser.as_mut() {
                crate::widgets::property_panel_browser::apply_live_state(
                    browser,
                    &state.editor_ui.browser_live,
                    node.id_str(),
                );
            }
            // "Scroll to" targets need the page, not just the node (#176).
            snapshot.interactions.sections =
                crate::widgets::property_panel_interactions::document_section_targets(state);
            snapshot.interactions.screens =
                crate::widgets::property_panel_interactions::document_screens(state);
            // Overlay frames may sit on any page (#372).
            snapshot.interactions.overlay_targets = de_editor_core::overlay_edit::overlay_targets(
                &state.doc,
                state.ui.active_page_index,
                state.selection.anchor.as_str(),
            );
            if !state.editor_ui.agent_settings.experimental_features_enabled {
                // The Widget section is an experimental surface. Hide it
                // unless opted in — the section's paint AND height both key
                // off `snapshot.widget`, so clearing it here removes the
                // section everywhere with no layout drift.
                snapshot.widget = None;
            }
            snapshot.is_instance = is_instance;
            // A node inside an instance that carries an override offers
            // "Reset override" (#166).
            snapshot.instance_override = authored_node.is_none()
                && state
                    .instance_override_at_anchor(&state.selection.anchor)
                    .is_some();
            // The snapshot sees a custom program on the node; one a preset
            // pick stashed lives in UI state.
            crate::widgets::property_panel_shader_body::attach_checks(&mut snapshot, node, state);
            snapshot.shader_custom_available |= snapshot.shader_preset.is_some()
                && state
                    .editor_ui
                    .custom_shader_bodies
                    .contains_key(&state.selection.anchor);
            if !is_instance
                && state
                    .components
                    .find_by_id(&state.selection.anchor)
                    .is_some()
            {
                snapshot.is_reusable = true;
            }
            apply_resolved_variable_colors(
                state,
                node,
                &mut snapshot,
                fill_ref.as_deref(),
                stroke_ref.as_deref(),
            );
            let mut panel = Self::build_from_snapshot(
                state, snapshot, fill_type, now_ms, false, fill_ref, stroke_ref,
            );
            if let Some(target) = authored_ref_target {
                let options = state.components.sorted_options();
                let has_alternative =
                    options.len() > 1 || options.first().is_some_and(|option| option.id != target);
                // A variant is named by its values, which its rows show
                // already; the set's name is the component's.
                panel.instance_component_name = state.selected_instance_set_name().or_else(|| {
                    options
                        .iter()
                        .find(|option| option.id == target)
                        .map(|option| option.name.clone())
                });
                panel.instance_component_target = Some(target);
                if has_alternative {
                    panel.instance_component_options = options;
                    panel.instance_component_picker_open =
                        state.editor_ui.instance_component_picker_open
                            && state.editor_ui.instance_component_picker_anchor
                                == state.selection.anchor.as_str();
                }
            }
            panel.component_props = state.panel_properties();
            panel.slots = state.panel_slots();
            if let (true, InteractionMenuTarget::SlotContent { slot, .. }) = (
                state.editor_ui.interaction_menu_open,
                state.editor_ui.interaction_menu_target,
            ) {
                panel.slot_choices = state.slot_choices(slot);
            }
            panel.variants = state.panel_variants();
            panel.image_panel_view =
                crate::widgets::property_panel_image_assets::image_panel_view(state, node);
            return Some(panel);
        }
        if state.selection_count() >= 2 {
            let snapshot = NodeSnapshot::from_multi_selection(state)?;
            let mut panel = Self::build_from_snapshot(
                state,
                snapshot,
                de_editor_core::FillType::Solid,
                now_ms,
                true,
                None,
                None,
            );
            // Selected masters can be combined into a set (#368).
            panel.variants = state.panel_variants();
            return Some(panel);
        }
        None
    }

    fn build_from_snapshot(
        state: &EditorState,
        mut snapshot: NodeSnapshot,
        fill_type: de_editor_core::FillType,
        now_ms: u64,
        is_multi: bool,
        fill_variable_ref: Option<String>,
        stroke_variable_ref: Option<String>,
    ) -> Self {
        snapshot.scale = crate::widgets::property_panel_scale::ScaleSummary::for_state(state);
        let ui = &state.editor_ui;
        let property_tab = ui.property_tab;
        let color_variables = color_variable_options(state);
        let color_variable_count = color_variables.len();
        let flex_layout = snapshot.flex_layout;
        let stroke_pin_applies = ui.stroke_edit_mode_anchor == state.selection.anchor.as_str();
        let stroke_edit_mode = ui
            .stroke_edit_mode
            .filter(|_| stroke_pin_applies)
            .unwrap_or_else(|| {
                let [top, right, bottom, left] = snapshot.stroke_side_widths();
                de_editor_core::PaddingEditMode::from_values(top, right, bottom, left)
            });
        // The Code tab's idle "N nodes selected" label reads the panel's
        // codegen snapshot. Overwrite the clone with the LIVE generation
        // targets (selection, else the active page's children — mirrors
        // the TS `nodeCount`) so the label tracks what Generate / Export
        // AI Bundle would actually run against this frame.
        let mut codegen = state.codegen.clone();
        codegen.selection_snapshot = live_codegen_target_ids(state);
        let corner_expand_open = ui.corner_expand_open && snapshot.supports_per_corner;
        let mut font_picker = ui.font_picker.clone();
        if ui.font_picker_purpose != Some(de_editor_core::FontPickerPurpose::PropertyText) {
            font_picker.open = false;
        }
        // Effects / Interactions menus are floating, owning surfaces.  Do not
        // carry a stale body-action hover into the immutable paint snapshot
        // while either menu is open: their downward-opening geometry can
        // overlap the next section's action row.
        let action_hover_blocked =
            ui.effect_add_picker_open || ui.interaction_menu_open || ui.compositing_picker.open;
        Self {
            id: WidgetId::new(2000),
            color_variable_picker_scroll: ui.property_color_variable_picker_scroll.offset.max(0.0),
            color_variable_picker_hover: ui.property_color_variable_picker_hover,
            snapshot,
            theme: theme_for(ui),
            density: ui.chrome_density,
            page_only: false,
            page_name: String::new(),
            page_background: None,
            labels: sections::PropertyLabels::for_editor_ui(ui),
            // Multi-select inputs are inert in v1 — broadcast edits
            // to all selected nodes lands later. Force focus to None
            // so the panel paints all values muted and hit_test
            // returns None (see `hit_test` is_multi short-circuit).
            focus: if is_multi {
                None
            } else {
                state.ui.property_focus
            },
            draft: if is_multi {
                String::new()
            } else {
                state.ui.property_input.text().to_owned()
            },
            input: if is_multi {
                jian_core::text_input::TextInputState::default()
            } else {
                state.ui.property_input.clone()
            },
            caret_pos: if is_multi {
                0
            } else {
                state.ui.property_input.caret()
            },
            select_all: !is_multi && state.ui.property_input.is_select_all(),
            now_ms,
            flex_layout,
            fill_type,
            fill_type_picker: ui.fill_type_picker.clone(),
            fill_type_picker_index: ui.fill_type_picker_index,
            compositing_picker: ui.compositing_picker.clone(),
            compositing_picker_target: ui.compositing_picker_target,
            instance_component_options: std::sync::Arc::from([]),
            instance_component_target: None,
            instance_component_name: None,
            component_props: Default::default(),
            variants: Default::default(),
            slots: Vec::new(),
            slot_choices: Vec::new(),
            instance_component_picker_open: false,
            corner_expand_open,
            sections_open: ui.inspector_sections,
            effect_add_picker_open: ui.effect_add_picker_open,
            interaction_menu_open: ui.interaction_menu_open,
            interaction_menu_target: ui.interaction_menu_target,
            interaction_menu_hover: ui.interaction_menu_hover,
            // Read only by the open Interactions popover; the scan walks
            // the screens' subtrees, so a closed popover skips it.
            screen_paths: if ui.interaction_menu_open {
                crate::widgets::property_panel_interactions::document_screen_paths(state)
            } else {
                Vec::new()
            },
            color_variable_picker_open: ui.property_color_variable_picker_open,
            color_variables,
            fill_variable_ref,
            stroke_variable_ref,
            color_variable_count,
            image_fill_popover_open: ui.image_fill_popover_open,
            font_picker,
            font_picker_search: ui.font_picker_search.clone(),
            system_font_families: ui.system_font_families.clone(),
            bundled_font_families: ui.bundled_font_families.clone(),
            imported_font_families: ui.imported_font_families.clone(),
            font_import_supported: ui.font_import_supported,
            font_picker_import_hover: ui.font_picker_import_hover,
            image_panel: ui.image_panel.clone(),
            image_panel_view: None,
            image_gen_profile: crate::widgets::property_panel_image_assets::image_gen_profile_view(
                state,
            ),
            font_weight_picker_open: ui.font_weight_picker_open,
            font_weight_picker_hover: ui.font_weight_picker_hover,
            font_weight_picker_pressed: match ui.pressed_button {
                Some(de_editor_core::ButtonPressTarget::FontWeightPicker(index)) => Some(index),
                _ => None,
            },
            action_hover: if is_multi || action_hover_blocked {
                None
            } else {
                ui.property_action_hover
            },
            action_pressed: if is_multi {
                None
            } else {
                match ui.pressed_button {
                    Some(de_editor_core::ButtonPressTarget::PropertyPanel(i)) => Some(i),
                    _ => None,
                }
            },
            layout_align_popover_open: ui.layout_align_popover_open,
            layout_align_popover_hover: ui.layout_align_popover_hover,
            stroke_edit_mode,
            stroke_mode_popover_open: ui.stroke_mode_popover_open,
            fill_menu_open: ui.fill_menu_open,
            export_section_open: ui.export_section_open,
            stroke_mode_popover_hover: ui.stroke_mode_popover_hover,
            is_multi,
            tab: property_tab,
            close_hovered: ui.property_close_hover,
            export_format: ui.export_format,
            export_scale: ui.export_scale,
            export_scale_picker_open: ui.export_scale_picker_open,
            export_format_picker_open: ui.export_format_picker_open,
            export_picker_hover: ui.export_picker_hover,
            effect_add_menu_hover: ui.effect_add_menu_hover,
            scroll: ui.property_panel_scroll.offset.max(0.0),
            locale: ui.effective_locale(),
            // Inert in the multi-select aggregate view.
            effect_param_focus: if is_multi {
                None
            } else {
                ui.effect_param_focus
            },
            codegen,
            codegen_pressed: match ui.pressed_button {
                Some(de_editor_core::ButtonPressTarget::Codegen(hover)) => Some(hover),
                _ => None,
            },
        }
    }
}

/// The node ids a code generation started THIS frame would target:
/// the selection when present, else the active page's children (TS
/// `getTargetNodes` / `nodeCount` in code-panel.tsx). Drives the Code
/// tab's idle node-count label.
fn live_codegen_target_ids(state: &EditorState) -> Vec<String> {
    use de_editor_core::PenNodeExt;
    if !state.selection.set.is_empty() {
        return state
            .selection
            .set
            .iter()
            .map(|id| id.as_str().to_string())
            .collect();
    }
    state
        .active_children()
        .iter()
        .map(|n| n.id_str().to_string())
        .collect()
}
