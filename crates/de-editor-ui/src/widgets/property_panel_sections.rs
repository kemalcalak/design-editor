//! Section paint helpers for [`crate::widgets::PropertyPanel`].
//! Split out of `property_panel.rs` to honor the 800-line file
//! ceiling. Each `paint_*_section` returns the y-coordinate just
//! below itself so the parent can chain them.

use crate::theme::Theme;
use crate::widgets::icons::Icon;
use crate::widgets::property_panel::NodeSnapshot;
use crate::widgets::property_panel_inputs::{
    input_height, pad_x, paint_input_with_icon_focused_state,
    paint_input_with_prefix_focused_state, paint_section_divider, paint_section_label,
    paint_text_input_view_value, SECTION_GAP,
};
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout};
use de_editor_core::PropertyFocus;

pub use crate::widgets::property_panel_effects::paint_effects_section;
pub use crate::widgets::property_panel_fill::{
    fill_type_label, paint_fill_section, paint_fill_type_picker,
};
pub use crate::widgets::property_panel_image_fill::{
    image_fill_popover_action_at, image_fill_popover_action_rects,
    image_fill_popover_adjustment_action_for_drag, image_fill_popover_contains,
    image_fill_popover_input_at, paint_image_fill_popover,
};
pub use crate::widgets::property_panel_inputs::format_color_hex as _format_color_hex_compat;
pub use crate::widgets::property_panel_interactions::paint_interactions_section;
pub use crate::widgets::property_panel_layer::paint_layer_section;

/// Hit-result for a click on the property panel — payload is the
/// input the click landed on (host stores in
/// `Document.ui.property_focus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyPanelHit {
    Input(PropertyFocus),
}

/// State plumbed from `PropertyPanel` down into the per-section
/// paint helpers so the focused input can render its primary
/// border + caret + draft text. Unused for non-editable rows.
pub struct EditContext<'a> {
    pub focus: Option<PropertyFocus>,
    pub draft: &'a str,
    pub input: &'a jian_core::text_input::TextInputState,
    /// Caret byte-index into `draft` (drafts are ASCII).
    pub caret: usize,
    /// Whether Ctrl/Cmd+A selected the focused draft.
    pub select_all: bool,
    pub now_ms: u64,
}

/// Resolved once at panel-construction time from `Document::t` so
/// every section's `paint_section_label` call gets the
/// locale-appropriate text without each helper hitting the
/// translation layer.
#[derive(Debug, Clone, Copy)]
pub struct PropertyLabels {
    pub tab_code: &'static str,
    pub create_component: &'static str,
    pub detach_component: &'static str,
    pub go_to_component: &'static str,
    pub detach_instance: &'static str,
    pub reset_override: &'static str,
    pub swap_component: &'static str,
    /// Component-property offers and the unbound marker (#367).
    pub text_property: &'static str,
    pub visibility_property: &'static str,
    pub instance_property: &'static str,
    pub color_property: &'static str,
    pub unbound_property: &'static str,
    /// Slot rows and the offer that declares one (#376).
    pub slot_property: &'static str,
    pub slot_add_preferred: &'static str,
    pub slot_add: &'static str,
    pub slot_reset: &'static str,
    pub slot_default: &'static str,
    pub slot_empty: &'static str,
    /// Variant rows (#368).
    pub combine_variants: &'static str,
    pub add_variant: &'static str,
    pub add_variant_axis: &'static str,
    pub nearest_variant: &'static str,
    pub position: &'static str,
    pub corner_per_corner: &'static str,
    /// The corner smoothing row (#389).
    pub corner_smoothing: &'static str,
    pub mixed: &'static str,
    pub flex_layout: &'static str,
    pub auto_layout: &'static str,
    pub size: &'static str,
    pub layer: &'static str,
    pub opacity: &'static str,
    pub polygon_sides: &'static str,
    /// A star's point-count label (in place of Sides).
    pub star_points: &'static str,
    pub star_inner_radius: &'static str,
    pub ellipse_start: &'static str,
    pub ellipse_sweep: &'static str,
    pub ellipse_inner_radius: &'static str,
    pub fill: &'static str,
    pub stroke: &'static str,
    pub stroke_inside: &'static str,
    pub stroke_center: &'static str,
    pub stroke_outside: &'static str,
    /// Cap / Join / Dash rows (#89); `stroke_round` labels both the
    /// round cap and the round join cell.
    pub stroke_cap: &'static str,
    pub stroke_join: &'static str,
    pub stroke_dash: &'static str,
    pub stroke_cap_none: &'static str,
    pub stroke_cap_square: &'static str,
    pub stroke_round: &'static str,
    pub stroke_join_miter: &'static str,
    pub stroke_join_bevel: &'static str,
    pub stroke_dash_solid: &'static str,
    pub stroke_dash_dashed: &'static str,
    pub stroke_dash_dotted: &'static str,
    /// Start / End / Miter rows and the swap tooltip (#389); the end
    /// names follow `property_panel_stroke_ends::END_CAPS`.
    pub stroke_start: &'static str,
    pub stroke_end: &'static str,
    pub stroke_miter: &'static str,
    pub stroke_swap_ends: &'static str,
    pub stroke_end_names: [&'static str; 8],
    /// The Width profile row (#389); the names follow
    /// `property_panel_stroke_ends::PROFILE_KEYS`.
    pub stroke_profile: &'static str,
    pub stroke_profile_names: [&'static str; 5],
    pub effects: &'static str,
    pub fill_rule_nonzero: &'static str,
    pub fill_rule_evenodd: &'static str,
    pub effects_add_shadow: &'static str,
    pub effects_add_inner_shadow: &'static str,
    pub effects_add_layer_blur: &'static str,
    pub effects_add_background_blur: &'static str,
    pub effects_add_shader: &'static str,
    pub export: &'static str,
    pub fill_width: &'static str,
    pub fill_height: &'static str,
    pub hug_width: &'static str,
    pub hug_height: &'static str,
    pub clip_content: &'static str,
}

impl PropertyLabels {
    /// Resolve every PropertyPanel chrome string against the editor's
    /// active locale (`EditorUiState.locale`).
    pub fn for_editor_ui(ui: &de_editor_core::editor_ui_state::EditorUiState) -> Self {
        // `pick` returns either the localised value or the English
        // fallback when the key isn't in the table. Both branches
        // are `&'static str` so the whole struct is `Copy` and
        // zero-allocation per build.
        let pick = |key: &'static str, fallback: &'static str| -> &'static str {
            let translated = crate::widgets::editor_state_ext::translate(ui, key);
            if translated == key {
                fallback
            } else {
                translated
            }
        };
        Self {
            tab_code: pick("rightPanel.code", "Code"),
            create_component: pick("property.createComponent", "Create Component"),
            detach_component: pick("property.detachComponent", "Detach Component"),
            go_to_component: pick("property.goToComponent", "Go to component"),
            detach_instance: pick("property.detachInstance", "Detach instance"),
            reset_override: pick("property.resetOverride", "Reset override"),
            swap_component: pick("property.swapComponent", "Swap"),
            text_property: pick("componentProps.text", "Text property"),
            visibility_property: pick("componentProps.visibility", "Visibility property"),
            instance_property: pick("componentProps.instance", "Instance property"),
            color_property: pick("componentProps.color", "Color property"),
            unbound_property: pick("componentProps.unbound", "unbound"),
            slot_property: pick("componentSlots.property", "Slot property"),
            slot_add_preferred: pick("componentSlots.addPreferred", "Add preferred component"),
            slot_add: pick("componentSlots.add", "Add component"),
            slot_reset: pick("componentSlots.reset", "Reset to default"),
            slot_default: pick("componentSlots.default", "Default content"),
            slot_empty: pick("componentSlots.empty", "Empty"),
            combine_variants: pick("variants.combine", "Combine as variants"),
            add_variant: pick("variants.addVariant", "Add variant"),
            add_variant_axis: pick("variants.addAxis", "Add axis"),
            nearest_variant: pick("variants.nearest", "No exact variant: nearest shown"),
            position: pick("size.position", "Position"),
            corner_per_corner: pick("property.cornerPerCorner", "Edit corners independently"),
            corner_smoothing: pick("property.cornerSmoothing", "Smoothing"),
            mixed: pick("property.mixed", "Mixed"),
            flex_layout: pick("layout.flexLayout", "Flex Layout"),
            auto_layout: pick("property.autoLayout", "Auto layout"),
            size: pick("layout.dimensions", "Size"),
            layer: pick("appearance.layer", "Layer"),
            opacity: pick("appearance.opacity", "Opacity"),
            polygon_sides: pick("polygon.sides", "Sides"),
            star_points: pick("star.points", "Points"),
            star_inner_radius: pick("star.innerRadius", "Inner radius"),
            ellipse_start: pick("ellipse.start", "Start"),
            ellipse_sweep: pick("ellipse.sweep", "Sweep"),
            ellipse_inner_radius: pick("ellipse.innerRadius", "Inner"),
            fill: pick("fill.title", "Fill"),
            stroke: pick("stroke.title", "Stroke"),
            stroke_inside: pick("stroke.inside", "Inside"),
            stroke_center: pick("stroke.center", "Center"),
            stroke_outside: pick("stroke.outside", "Outside"),
            stroke_cap: pick("stroke.cap", "Cap"),
            stroke_join: pick("stroke.join", "Join"),
            stroke_dash: pick("stroke.dash", "Dash"),
            stroke_cap_none: pick("stroke.capNone", "None"),
            stroke_cap_square: pick("stroke.capSquare", "Square"),
            stroke_round: pick("stroke.round", "Round"),
            stroke_join_miter: pick("stroke.joinMiter", "Miter"),
            stroke_join_bevel: pick("stroke.joinBevel", "Bevel"),
            stroke_dash_solid: pick("stroke.dashSolid", "Solid"),
            stroke_dash_dashed: pick("stroke.dashDashed", "Dashed"),
            stroke_dash_dotted: pick("stroke.dashDotted", "Dotted"),
            stroke_start: pick("stroke.start", "Start"),
            stroke_end: pick("stroke.end", "End"),
            stroke_miter: pick("stroke.miter", "Miter"),
            stroke_swap_ends: pick("stroke.swapEnds", "Swap ends"),
            stroke_end_names: crate::widgets::property_panel_stroke_ends::END_CAP_KEYS
                .map(|(key, fallback)| pick(key, fallback)),
            stroke_profile: pick("stroke.profile", "Width"),
            stroke_profile_names: crate::widgets::property_panel_stroke_ends::PROFILE_KEYS
                .map(|(key, fallback)| pick(key, fallback)),
            effects: pick("effects.title", "Effects"),
            fill_rule_nonzero: pick("fill.ruleNonzero", "Nonzero"),
            fill_rule_evenodd: pick("fill.ruleEvenodd", "Even-odd"),
            effects_add_shadow: pick("effects.addShadow", "Shadow"),
            effects_add_inner_shadow: pick("effects.addInnerShadow", "Inner shadow"),
            effects_add_layer_blur: pick("effects.addLayerBlur", "Layer blur"),
            effects_add_background_blur: pick("effects.addBackgroundBlur", "Background blur"),
            effects_add_shader: pick("effects.addShader", "Shader"),
            export: pick("export.title", "Export"),
            fill_width: pick("layout.fillWidth", "Fill Width"),
            fill_height: pick("layout.fillHeight", "Fill Height"),
            hug_width: pick("layout.hugWidth", "Hug Width"),
            hug_height: pick("layout.hugHeight", "Hug Height"),
            clip_content: pick("layout.clipContent", "Clip Content"),
        }
    }
}

impl<'a> EditContext<'a> {
    /// Convenience for paint helpers — returns the value to render
    /// for the given field: the live edit draft when this field is
    /// focused, or the snapshot fallback otherwise.
    pub fn value_for<'b>(&'b self, focus: PropertyFocus, fallback: &'b str) -> &'b str {
        if self.focus == Some(focus) {
            self.draft
        } else {
            fallback
        }
    }

    /// Whether the caret blink is currently in its visible phase —
    /// for editable surfaces (effect params) that don't key off a
    /// `PropertyFocus`.
    pub fn caret_blink_on(&self) -> bool {
        self.input.caret_visible(self.now_ms)
    }

    /// Caret byte-offset for `focus` when it is the focused field
    /// and the blink is on — `None` otherwise. Drives caret paint;
    /// the offset is clamped into the draft so a stale value is safe.
    pub fn caret_at(&self, focus: PropertyFocus) -> Option<usize> {
        if self.focus == Some(focus) && self.input.caret_visible(self.now_ms) {
            Some(self.input.caret().min(self.draft.len()))
        } else {
            None
        }
    }

    pub fn select_all_at(&self, focus: PropertyFocus) -> bool {
        self.focus == Some(focus) && self.select_all && !self.draft.is_empty()
    }

    pub fn input_at(&self, focus: PropertyFocus) -> Option<&jian_core::text_input::TextInputState> {
        (self.focus == Some(focus)).then_some(self.input)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint_input_view_at(
        &self,
        cx: &mut PaintCx<'_>,
        theme: &Theme,
        focus: PropertyFocus,
        rect: Rect,
        font_size: f32,
        pad_x: f32,
        baseline_y: f32,
    ) -> bool {
        let Some(input) = self.input_at(focus) else {
            return false;
        };
        paint_text_input_view_value(
            cx,
            theme,
            input,
            rect,
            font_size,
            pad_x,
            baseline_y,
            self.now_ms,
        );
        true
    }

    /// [`Self::paint_input_view_at`] in the mono face, for the hex
    /// fields whose unfocused value paints in [`text_metrics::MONO_FONT_FAMILY`].
    ///
    /// [`text_metrics::MONO_FONT_FAMILY`]: crate::widgets::text_metrics::MONO_FONT_FAMILY
    #[allow(clippy::too_many_arguments)]
    pub fn paint_mono_input_view_at(
        &self,
        cx: &mut PaintCx<'_>,
        theme: &Theme,
        focus: PropertyFocus,
        rect: Rect,
        font_size: f32,
        pad_x: f32,
        baseline_y: f32,
    ) -> bool {
        let Some(input) = self.input_at(focus) else {
            return false;
        };
        crate::widgets::property_panel_text_input::paint_text_input_view_value_in_family(
            cx,
            theme,
            input,
            rect,
            font_size,
            pad_x,
            baseline_y,
            self.now_ms,
            crate::widgets::text_metrics::MONO_FONT_FAMILY,
        );
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint_selection_at(
        &self,
        cx: &mut PaintCx<'_>,
        theme: &Theme,
        focus: PropertyFocus,
        value: &str,
        text_x: f32,
        baseline_y: f32,
        font_size: f32,
        max_x: f32,
    ) {
        if self.select_all_at(focus) {
            crate::widgets::text_selection::paint_single_line_selection(
                cx, theme, value, text_x, baseline_y, font_size, max_x,
            );
        }
    }
}

// Layout constants + shared paint helpers live in
// `property_panel_inputs.rs` and are imported via the pub-use
// block above.

/// Re-exports for back-compat — the layout walkers + the
/// `VisibleSections` / `SizeFlags` state live in
/// `property_panel_layout.rs` now.
pub use crate::widgets::property_panel_layout::{
    action_button_rects, action_button_rects_with_fill_picker, editable_input_rects,
    fill_body_height, fill_type_toggle_action_rect, property_panel_content_height, SizeFlags,
    VisibleSections,
};

// ── Create-component button ───────────────────────────────────────
// ── Position section ──────────────────────────────────────────────

// Paint-context + geometry args threaded through; a struct adds no gain.
#[allow(clippy::too_many_arguments)]
pub fn paint_position_section(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    edit: &EditContext<'_>,
    labels: &PropertyLabels,
    show_radius: bool,
    corner_expanded: bool,
    smoothing: Option<f32>,
    show_size: bool,
    x: f32,
    y: f32,
    width: f32,
) -> f32 {
    let per_corner_expanded = corner_expanded && snapshot.supports_per_corner;
    let mut y = paint_section_label(cx, theme, labels.position, x, y, width);
    let usable_w = width - pad_x() * 2.0;
    let half_w = (usable_w - 8.0) / 2.0;
    let x_rect = Rect {
        origin: Point2D::new(x + pad_x(), y),
        size: Point2D::new(half_w, input_height()),
    };
    let y_rect = Rect {
        origin: Point2D::new(x + pad_x() + half_w + 8.0, y),
        size: Point2D::new(half_w, input_height()),
    };
    let x_value = snapshot.x.to_string();
    paint_input_with_prefix_focused_state(
        cx,
        theme,
        x_rect,
        "X",
        edit.value_for(PropertyFocus::PositionX, &x_value),
        edit.focus == Some(PropertyFocus::PositionX),
        edit.caret_at(PropertyFocus::PositionX),
        edit.select_all_at(PropertyFocus::PositionX),
        edit.input_at(PropertyFocus::PositionX),
        edit.now_ms,
    );
    let y_value = snapshot.y.to_string();
    paint_input_with_prefix_focused_state(
        cx,
        theme,
        y_rect,
        "Y",
        edit.value_for(PropertyFocus::PositionY, &y_value),
        edit.focus == Some(PropertyFocus::PositionY),
        edit.caret_at(PropertyFocus::PositionY),
        edit.select_all_at(PropertyFocus::PositionY),
        edit.input_at(PropertyFocus::PositionY),
        edit.now_ms,
    );
    y += input_height() + 6.0;
    if show_size {
        paint_size_inputs(cx, theme, snapshot, edit, x, y, half_w);
        y += input_height() + 6.0;
    }
    // Rotation input — TS uses RotateCw glyph; we render with an
    // icon-prefixed pill that accepts editable degree values.
    let rotation_rect = Rect {
        origin: Point2D::new(x + pad_x(), y),
        size: Point2D::new(half_w, input_height()),
    };
    let rotation_value = format!("{}", snapshot.rotation_deg.round() as i32);
    paint_input_with_icon_focused_state(
        cx,
        theme,
        rotation_rect,
        Icon::RotateCw,
        edit.value_for(PropertyFocus::Rotation, &rotation_value),
        Some("°"),
        edit.focus == Some(PropertyFocus::Rotation),
        edit.caret_at(PropertyFocus::Rotation),
        edit.select_all_at(PropertyFocus::Rotation),
        edit.input_at(PropertyFocus::Rotation),
        edit.now_ms,
    );
    if show_radius {
        // Corner radius (R) — editable input bound to Node::corner_radius
        // via PropertyFocus::PositionR.
        let (r_rect, toggle_rect) = if snapshot.supports_per_corner {
            crate::widgets::property_panel_corner::uniform_and_toggle_rects(x, y, width)
        } else {
            (
                Rect {
                    origin: Point2D::new(x + pad_x() + half_w + 8.0, y),
                    size: Point2D::new(half_w, input_height()),
                },
                Rect::xywh(0.0, 0.0, 0.0, 0.0),
            )
        };
        if !per_corner_expanded {
            let mixed =
                !crate::widgets::property_panel_corner::radii_are_uniform(snapshot.corner_radii);
            let r_value = if mixed {
                labels.mixed.to_string()
            } else {
                format!("{}", snapshot.corner_radius.round() as i32)
            };
            paint_input_with_prefix_focused_state(
                cx,
                theme,
                r_rect,
                "R",
                edit.value_for(PropertyFocus::PositionR, &r_value),
                edit.focus == Some(PropertyFocus::PositionR),
                edit.caret_at(PropertyFocus::PositionR),
                edit.select_all_at(PropertyFocus::PositionR),
                edit.input_at(PropertyFocus::PositionR),
                edit.now_ms,
            );
        }
        if snapshot.supports_per_corner {
            crate::widgets::property_panel_corner::paint_toggle(
                cx,
                theme,
                toggle_rect,
                corner_expanded,
            );
        }
    }
    y += input_height();
    if show_radius && per_corner_expanded {
        crate::widgets::property_panel_corner::paint_grid(
            cx,
            theme,
            edit,
            snapshot.corner_radii,
            x,
            y,
            width,
        );
        y += crate::widgets::property_panel_corner::corner_grid_extra_height();
    }
    if let Some(smoothing) = smoothing.filter(|_| show_radius) {
        use crate::widgets::property_panel_corner_smoothing as row;
        row::paint(
            cx,
            theme,
            labels.corner_smoothing,
            smoothing,
            edit,
            row::row_rects(x, y, width),
        );
        y += row::smoothing_row_height();
    }
    y += 12.0;
    paint_section_divider(cx, theme, x, y, width);
    y + SECTION_GAP
}

/// The W / H pair, painted on Position's second row (#30).
fn paint_size_inputs(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    edit: &EditContext<'_>,
    x: f32,
    y: f32,
    half_w: f32,
) {
    let w_rect = Rect {
        origin: Point2D::new(x + pad_x(), y),
        size: Point2D::new(half_w, input_height()),
    };
    let h_rect = Rect {
        origin: Point2D::new(x + pad_x() + half_w + 8.0, y),
        size: Point2D::new(half_w, input_height()),
    };
    // Sizing mode and the numeric editor are complementary. Fill / Hug
    // stays selected below while this row exposes the resolved snapshot
    // size; committing a number replaces that axis with fixed sizing.
    let w_value = snapshot.width.to_string();
    paint_input_with_prefix_focused_state(
        cx,
        theme,
        w_rect,
        "W",
        edit.value_for(PropertyFocus::SizeW, &w_value),
        edit.focus == Some(PropertyFocus::SizeW),
        edit.caret_at(PropertyFocus::SizeW),
        edit.select_all_at(PropertyFocus::SizeW),
        edit.input_at(PropertyFocus::SizeW),
        edit.now_ms,
    );
    let h_value = snapshot.height.to_string();
    paint_input_with_prefix_focused_state(
        cx,
        theme,
        h_rect,
        "H",
        edit.value_for(PropertyFocus::SizeH, &h_value),
        edit.focus == Some(PropertyFocus::SizeH),
        edit.caret_at(PropertyFocus::SizeH),
        edit.select_all_at(PropertyFocus::SizeH),
        edit.input_at(PropertyFocus::SizeH),
        edit.now_ms,
    );
}

// ── Size section ──────────────────────────────────────────────────

// Paint-context + geometry args threaded through; a struct adds no gain.
#[allow(clippy::too_many_arguments)]
pub fn paint_size_section(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    labels: &PropertyLabels,
    flags: SizeFlags,
    show_clip_content: bool,
    titled: bool,
    x: f32,
    y: f32,
    width: f32,
) -> f32 {
    // Under Auto layout the boxes are its closing rows (#30); alone they
    // keep a title.
    let mut y = if titled {
        paint_section_label(cx, theme, labels.size, x, y, width)
    } else {
        y
    };
    let usable_w = width - pad_x() * 2.0;
    let half_w = (usable_w - 8.0) / 2.0;
    let row_h = crate::widgets::property_panel_inputs::size_check_row_height();
    paint_check_row(
        cx,
        theme,
        x + pad_x(),
        y,
        half_w,
        labels.fill_width,
        flags.fill_width,
        row_h,
    );
    paint_check_row(
        cx,
        theme,
        x + pad_x() + half_w + 8.0,
        y,
        half_w,
        labels.fill_height,
        flags.fill_height,
        row_h,
    );
    y += row_h;
    paint_check_row(
        cx,
        theme,
        x + pad_x(),
        y,
        half_w,
        labels.hug_width,
        flags.hug_width,
        row_h,
    );
    paint_check_row(
        cx,
        theme,
        x + pad_x() + half_w + 8.0,
        y,
        half_w,
        labels.hug_height,
        flags.hug_height,
        row_h,
    );
    y += row_h;
    if show_clip_content {
        paint_check_row(
            cx,
            theme,
            x + pad_x(),
            y,
            usable_w,
            labels.clip_content,
            flags.clip_content,
            row_h,
        );
        y += row_h;
    }
    y += 12.0;
    paint_section_divider(cx, theme, x, y, width);
    y + SECTION_GAP
}

/// Checkbox + label. `w` is the half-column the pair occupies; the label is
/// fitted to what is left of it after the 16px box and its gutter, because a
/// long localized label ("Remplir la hauteur", "高さに合わせる") otherwise
/// runs straight over the neighbouring column and off the rail's right edge.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_check_row(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    checked: bool,
    row_h: f32,
) {
    let box_size = crate::widgets::property_panel_inputs::size_check_box_size();
    let label_x = crate::widgets::property_panel_inputs::size_check_label_offset();
    let box_rect = Rect {
        origin: Point2D::new(x, y + (row_h - box_size) / 2.0),
        size: Point2D::new(box_size, box_size),
    };
    jian_widgets::components::checkbox::Checkbox {
        checked,
        enabled: true,
    }
    .paint(
        cx.backend,
        box_rect,
        &crate::widgets::button::tokens_from_theme(theme),
    );
    let label =
        crate::widgets::text_metrics::fit_chrome(cx.backend, label, (w - label_x).max(0.0), 12.0);
    let lbl = TextLayout::single_run(
        &label,
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        12.0,
        (theme.foreground).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend
        .draw_text(&lbl, Point2D::new(x + label_x, y + row_h / 2.0 + 5.0));
}

// ── Effects section ───────────────────────────────────────────────
// `paint_effects_section` + its row helpers live in
// `property_panel_effects.rs` (split out at the 800-line cap);
// re-exported below so callers keep using `sections::*`.

// ── Export section ────────────────────────────────────────────────
// Paint code lives in `property_panel_export.rs` (split out to keep
// this file under the 800-line ceiling); re-exported so callers
// keep using `sections::*`.
pub use crate::widgets::property_panel_export::{
    export_scale_label, paint_export_picker, paint_export_section,
};

// All shared paint primitives + layout constants are imported
// from `property_panel_inputs` via the `pub use` block earlier in
// this file. Keep section-paint helpers here.
