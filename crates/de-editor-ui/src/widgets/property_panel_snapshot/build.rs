//! `impl NodeSnapshot` — the stroke accessors plus the three snapshot
//! constructors (single node, multi-selection aggregate, and the
//! neutral Code-tab placeholder).
//!
//! Split out of `property_panel_snapshot.rs` to keep both files under
//! the design-editor 800-line cap.

use super::node_props::*;
use super::widget_props::{text_summary_of, widget_summary_of};
use super::{color_from_hex, EffectSummary, LayoutPaddingSummary, NodeSnapshot};
use super::{fill_props, node_kind_of, stroke_align_for_scene, stroke_sides_for_scene};
use crate::layout_scene::{NodeKind, SceneStroke};
use crate::widgets::property_panel_action::{LayoutAlignValue, LayoutJustifyValue, SizingMode};
use crate::widgets::property_panel_layout_ops::{sizing_mode_of, takes_sizing_modes};
use crate::Color;
use de_editor_core::pen_node_ext::PenNodeExt;
use de_editor_core::EditorState;
use jian_ops_schema::node::PenNode;

impl NodeSnapshot {
    /// Slate-gray placeholder shown for the stroke swatch + hex input
    /// when the node has no parseable solid stroke (`#374151`). The paint
    /// routine AND the edit-seed path MUST read this same value so that
    /// clicking into the hex input doesn't change the displayed color.
    pub(crate) const DEFAULT_STROKE_SWATCH: Color = Color {
        r: 0x37 as f32 / 255.0,
        g: 0x41 as f32 / 255.0,
        b: 0x51 as f32 / 255.0,
        a: 1.0,
    };

    /// The color the stroke swatch + hex input should display: the
    /// node's solid stroke color, or the slate placeholder when unset.
    /// Single source of truth so paint and the click-to-edit seed can
    /// never drift (the bug where the seed defaulted to `#000000`).
    /// `pub` so the host seed path (de-host-native) reads the same value.
    pub fn stroke_swatch_color(&self) -> Color {
        self.stroke
            .map(|s| s.color)
            .unwrap_or(Self::DEFAULT_STROKE_SWATCH)
    }

    /// How one side takes its size.
    pub fn sizing_mode(&self, width: bool) -> SizingMode {
        let (fill, hug) = if width {
            (self.size_fill_width, self.size_hug_width)
        } else {
            (self.size_fill_height, self.size_hug_height)
        };
        match (fill, hug) {
            (true, _) => SizingMode::Fill,
            (_, true) => SizingMode::Hug,
            _ => SizingMode::Fixed,
        }
    }

    /// Blend, mask or corner smoothing is set, so Appearance shows its
    /// extra rows by itself.
    pub fn uses_more_appearance(&self) -> bool {
        use jian_ops_schema::style::BlendMode;
        let blends = self
            .blend_mode
            .as_ref()
            .is_some_and(|mode| *mode != BlendMode::Normal);
        let smooths = self.has_corner_radius && self.corner_smoothing.is_some_and(|s| s > 0.0);
        blends || smooths || self.mask_type.is_some()
    }

    /// Stroke widths in `[top, right, bottom, left]` order for the
    /// side-specific stroke controls. Uniform strokes expand to all
    /// four sides so each input has a concrete value.
    pub fn stroke_side_widths(&self) -> [f32; 4] {
        self.stroke
            .map(|stroke| stroke.sides.unwrap_or([stroke.width; 4]))
            .unwrap_or([0.0; 4])
    }

    /// One side's stroke width for focus seeding.
    pub fn stroke_side_width_for(&self, focus: de_editor_core::PropertyFocus) -> Option<f32> {
        use de_editor_core::PropertyFocus as F;
        let widths = self.stroke_side_widths();
        match focus {
            F::StrokeTopWidth => Some(widths[0]),
            F::StrokeRightWidth => Some(widths[1]),
            F::StrokeBottomWidth => Some(widths[2]),
            F::StrokeLeftWidth => Some(widths[3]),
            _ => None,
        }
    }

    /// Build an aggregate snapshot for a multi-node selection.
    /// Returns None when nothing on the active page resolves from
    /// `selected_set`. Uses `Document::selection_bounds` (the union
    /// of every selected node's `aggregate_bounds`) for x/y/w/h.
    /// Rotation / fill / stroke are zeroed in v1 — broadcasting
    /// "Mixed" or per-axis aggregation is a follow-up; the panel
    /// hides those inputs anyway since `is_multi` flips them
    /// inert.
    /// Neutral placeholder snapshot for the selection-independent Code
    /// tab: the panel must stay alive with an EMPTY selection (the TS
    /// code-panel falls back to the active page's children), but the
    /// Design sections that read the snapshot are never painted on the
    /// Code tab, so every field takes the same inert defaults as the
    /// multi-select aggregate.
    pub(crate) fn empty_for_code_tab() -> Self {
        Self {
            kind: String::new(),
            name: String::new(),
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            opacity_percent: 100.0,
            blend_mode: None,
            mask_type: None,
            rotation_deg: 0.0,
            corner_radius: 0.0,
            corner_radii: [0.0; 4],
            supports_per_corner: false,
            corner_smoothing: None,
            polygon_sides: None,
            star_inner_percent: None,
            ellipse_arc: None,
            flex_layout: de_editor_core::FlexLayout::Free,
            layout_justify: LayoutJustifyValue::Start,
            layout_align: LayoutAlignValue::Start,
            layout_gap: 0.0,
            layout_padding: LayoutPaddingSummary::ZERO,
            layout_grid: Default::default(),
            size_fill_width: false,
            size_fill_height: false,
            size_hug_width: false,
            size_hug_height: false,
            takes_sizing_modes: false,
            sized_by_layers: false,
            size_clip_content: false,
            can_clip_content: false,
            has_corner_radius: false,
            can_create_component: false,
            is_image_node: false,
            video: None,
            icon: None,
            text: None,
            widget: None,
            annotation: None,
            script: None,
            browser: None,
            fill: None,
            fill_opacity: 1.0,
            fills: Vec::new(),
            path_fill_rule: None,
            stroke: None,
            gradient_angle: None,
            gradient_stops: Vec::new(),
            image_fill: None,
            effects: Vec::new(),
            interactions: crate::widgets::property_panel_interactions::InteractionSummary::default(
            ),
            // Neutral default — the Code tab never consults the
            // kind-driven capability mask.
            kind_variant: NodeKind::Frame,
            kind_icon: crate::widgets::icons::Icon::Hash,
            is_instance: false,
            instance_override: false,
            is_reusable: false,
            locked: false,
            flip_x: false,
            flip_y: false,
            vector_points: None,
            path_ops: Default::default(),
            scale: None,
            shader_preset: None,
            shader_custom_available: false,
            mesh_lattice: None,
            stroke_style: None,
        }
    }

    pub(crate) fn from_multi_selection(state: &EditorState) -> Option<Self> {
        // Confirm at least 2 selected ids resolve on the active
        // page — bails on cross-page selections but NOT on
        // all-zero-size selections (matches single-select
        // semantics, which paint the panel even for a 0x0 node).
        if state.selection_count() < 2 {
            return None;
        }
        // `selection_bounds` returns `None` when nothing resolves;
        // an empty union still paints (zeroed) like single-select.
        if state.selected_node().is_none() && state.selection_bounds().is_none() {
            return None;
        }
        let bounds = state
            .selection_bounds()
            .unwrap_or(de_editor_core::DocRect::ZERO);
        let n = state.selection_count();
        Some(Self {
            kind: format!("{} items", n),
            name: format!("{} selected", n),
            x: bounds.x.round() as i32,
            y: bounds.y.round() as i32,
            width: bounds.w.round() as i32,
            height: bounds.h.round() as i32,
            opacity_percent: 100.0,
            blend_mode: None,
            mask_type: None,
            rotation_deg: 0.0,
            corner_radius: 0.0,
            corner_radii: [0.0; 4],
            supports_per_corner: false,
            corner_smoothing: None,
            polygon_sides: None,
            star_inner_percent: None,
            ellipse_arc: None,
            flex_layout: de_editor_core::FlexLayout::Free,
            layout_justify: LayoutJustifyValue::Start,
            layout_align: LayoutAlignValue::Start,
            layout_gap: 0.0,
            layout_padding: LayoutPaddingSummary::ZERO,
            layout_grid: Default::default(),
            size_fill_width: false,
            size_fill_height: false,
            size_hug_width: false,
            size_hug_height: false,
            takes_sizing_modes: false,
            sized_by_layers: false,
            size_clip_content: false,
            can_clip_content: false,
            has_corner_radius: false,
            can_create_component: false,
            is_image_node: false,
            video: None,
            icon: None,
            text: None,
            widget: None,
            annotation: None,
            script: None,
            browser: None,
            fill: None,
            fill_opacity: 1.0,
            // Multi-select hides the Fill section (see `for_multi`),
            // so it carries no per-fill rows.
            fills: Vec::new(),
            path_fill_rule: None,
            stroke: None,
            gradient_angle: None,
            gradient_stops: Vec::new(),
            image_fill: None,
            // Multi-select shows no per-effect rows — the Effects
            // section paints just its header + the add affordance.
            effects: Vec::new(),
            // Multi-select hides Interactions entirely (see
            // `SectionCapabilities::for_multi`) — editing one node's
            // `events` across a broadcast selection is a follow-up.
            interactions: crate::widgets::property_panel_interactions::InteractionSummary::default(
            ),
            // `kind_variant` is informational for the snapshot
            // header label only — the paint capability mask is
            // driven by `SectionCapabilities::for_multi()` instead
            // of `for_kind`, see `paint`. Frame chosen so any
            // future kind-specific lookups paint a neutral default.
            kind_variant: NodeKind::Frame,
            kind_icon: crate::widgets::icons::Icon::Hash,
            is_instance: false,
            instance_override: false,
            is_reusable: false,
            locked: false,
            flip_x: false,
            flip_y: false,
            vector_points: None,
            path_ops: Default::default(),
            scale: None,
            shader_preset: None,
            shader_custom_available: false,
            mesh_lattice: None,
            stroke_style: None,
        })
    }

    /// Build the snapshot from a canonical `PenNode`. Geometry uses
    /// `aggregate_bounds` so Group / unbounded container nodes report
    /// the visual extent of their subtree instead of "0 × 0".
    /// `is_top_level` gates the Interactions section's Screen row —
    /// only a page-root child's `screen` marker is ever meaningful
    /// (see `wire_screen_navigation`'s contract); the caller alone
    /// knows the selection's position in the tree.
    pub(crate) fn from_node(node: &PenNode, is_top_level: bool) -> Self {
        let base = node.base();
        let kind = node_kind_of(node);
        let bounds = de_editor_core::aggregate_bounds(node);
        // Corner radius — only the container variants carry one;
        // a `PerCorner` radius reports its top-left corner.
        let corner_radius = container_corner_radius(node);
        let corner_radii = container_corner_radii(node).unwrap_or([corner_radius; 4]);
        let fill = de_editor_core::first_solid_fill_hex(node).and_then(color_from_hex);
        // A node can carry a stroke WIDTH with no solid color — e.g. set
        // via the width input before a color is chosen, where
        // `cmd_set_node_stroke_width` attaches a fresh stroke with
        // `fill: None`; a gradient stroke may be 0 wide. The stroke the node
        // carries is what counts, never its width or colour: a stroke read
        // as missing gets a second paint from the section's "+". Without a
        // solid colour it takes the slate placeholder
        // (`stroke_swatch_color`).
        let stroke_color = de_editor_core::first_solid_stroke_hex(node).and_then(color_from_hex);
        let stroke_width = de_editor_core::fills::node_stroke_width(node);
        let stroke = match (stroke_color, stroke_width) {
            (Some(color), _) => Some(SceneStroke {
                color,
                width: stroke_width.unwrap_or(1.0) as f32,
                sides: stroke_sides_for_scene(node),
                align: stroke_align_for_scene(node),
                style: Default::default(),
            }),
            (None, Some(width)) => Some(SceneStroke {
                color: Self::DEFAULT_STROKE_SWATCH,
                width: width as f32,
                sides: stroke_sides_for_scene(node),
                align: stroke_align_for_scene(node),
                style: Default::default(),
            }),
            (None, None) => None,
        };
        let sizing = [true, false].map(|width| sizing_mode_of(node, width));
        Self {
            // A script lays out as a frame but names its own kind (#19).
            kind: match node {
                PenNode::Script(_) => "Script".to_string(),
                PenNode::Boolean(_) => "Boolean".to_string(),
                _ => kind.label().to_string(),
            },
            name: base.name.clone().unwrap_or_default(),
            x: bounds.x.round() as i32,
            y: bounds.y.round() as i32,
            width: bounds.w.round() as i32,
            height: bounds.h.round() as i32,
            opacity_percent: node_opacity_percent(node),
            blend_mode: de_editor_core::node_blend_mode(node),
            mask_type: de_editor_core::node_mask_type(node),
            // `base.rotation` is stored in degrees by the canonical
            // schema; the snapshot's `rotation_deg` wants degrees.
            rotation_deg: base.rotation.unwrap_or(0.0) as f32,
            corner_radius,
            corner_radii,
            supports_per_corner: container_corner_radii(node).is_some(),
            // Only a rounded corner has anything to smooth.
            corner_smoothing: (has_corner_radius(node) && corner_radii.iter().any(|r| *r > 0.0))
                .then(|| de_editor_core::command_node_attrs::corners::node_corner_smoothing(node))
                .flatten(),
            polygon_sides: polygon_sides_of(node),
            star_inner_percent: star_inner_percent_of(node),
            ellipse_arc: ellipse_arc_of(node),
            flex_layout: flex_layout_of(node),
            layout_justify: layout_justify_of(node),
            layout_align: layout_align_of(node),
            layout_gap: layout_gap_of(node),
            layout_padding: layout_padding_of(node),
            layout_grid: layout_grid_of(node),
            size_fill_width: sizing[0] == SizingMode::Fill,
            size_fill_height: sizing[1] == SizingMode::Fill,
            size_hug_width: sizing[0] == SizingMode::Hug,
            size_hug_height: sizing[1] == SizingMode::Hug,
            takes_sizing_modes: takes_sizing_modes(node),
            sized_by_layers: de_editor_core::is_sized_by_layers(node),
            size_clip_content: clip_content_of(node),
            can_clip_content: can_clip_content(node),
            has_corner_radius: has_corner_radius(node),
            can_create_component: can_create_component(node),
            is_image_node: matches!(node, PenNode::Image(_)),
            video: video_summary_of(node),
            icon: icon_summary_of(node),
            text: text_summary_of(node),
            widget: widget_summary_of(node),
            annotation: crate::widgets::property_panel_annotation::annotation_summary_of(node),
            // Filled with the run status by the panel builder, which has the state.
            script: None,
            browser: crate::widgets::property_panel_browser::browser_summary_of(node),
            fill,
            fill_opacity: de_editor_core::first_solid_fill_opacity(node),
            fills: fill_props::fills_of(node),
            path_fill_rule: match node {
                PenNode::Path(path) => Some(
                    path.fill_rule
                        .unwrap_or(jian_ops_schema::node::path::PathFillRule::Nonzero),
                ),
                _ => None,
            },
            stroke,
            gradient_angle: fill_props::gradient_angle_of(node),
            gradient_stops: fill_props::gradient_stops_of(node),
            image_fill: de_editor_core::first_image_fill_summary(node)
                .or_else(|| de_editor_core::image_node_summary(node)),
            effects: de_editor_core::node_effects(node)
                .iter()
                .map(EffectSummary::from_pen_effect)
                .collect(),
            interactions: crate::widgets::property_panel_interactions::interactions_of(
                node,
                is_top_level,
            ),
            kind_variant: kind,
            kind_icon: crate::widgets::layer_panel_walkers::icon_for_node(node),
            is_instance: false,
            instance_override: false,
            is_reusable: matches!(node, PenNode::Frame(f) if f.reusable == Some(true)),
            locked: base.locked == Some(true),
            flip_x: base.flip_x == Some(true),
            flip_y: base.flip_y == Some(true),
            vector_points: None,
            path_ops: Default::default(),
            scale: None,
            shader_preset: de_editor_core::shader_presets::primary_shader_preset(node),
            shader_custom_available: de_editor_core::shader_presets::primary_custom_shader(node)
                .is_some(),
            mesh_lattice: de_editor_core::mesh_lattice::primary_mesh_lattice(node),
            stroke_style: super::stroke_style_summary(node),
        }
    }
}
