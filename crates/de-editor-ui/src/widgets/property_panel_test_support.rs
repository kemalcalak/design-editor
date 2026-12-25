//! Shared fixtures for the property-panel test modules
//! (`property_panel_tests`, `property_panel_multi_select_tests`,
//! `property_panel_image_fill_tests`). Kept in one place so the topic
//! test files don't duplicate the `EditorState` builder, the visible-
//! section projection, or the paint-op-counting `RenderBackend`.

use super::property_panel::{PropertyPanel, SectionCapabilities};
use super::property_panel_sections as sections;
use crate::widgets::{PaintCx, Widget};
use crate::{Color, ImageAdjustments, ImageBlendMode, ImageDrawMode, Point2D, Rect};
use de_editor_core::EditorState;

/// Build an `EditorState` from a canonical-schema JSON fixture.
pub(super) fn state_from(src: &str) -> EditorState {
    let doc = jian_ops_schema::load_str(src)
        .expect("property-panel fixture parses")
        .value;
    EditorState::from_document(doc)
}

/// Project the panel's snapshot onto the `VisibleSections` the layout
/// walkers consume — mirrors what `PropertyPanel::paint` derives.
pub(super) fn visible_for(panel: &PropertyPanel) -> sections::VisibleSections {
    let caps = SectionCapabilities::for_kind(&panel.snapshot.kind_variant);
    sections::VisibleSections {
        scale: false,
        create_component: panel.snapshot.is_instance
            || panel.snapshot.instance_override
            || (caps.create_component && panel.snapshot.can_create_component),
        component_button: if panel.snapshot.instance_override {
            crate::widgets::property_panel_visibility::ComponentButtonState::InstanceOverride
        } else if panel.snapshot.is_instance {
            crate::widgets::property_panel_visibility::ComponentButtonState::Instance {
                component_count: panel.instance_component_options.len(),
                picker_open: panel.instance_component_picker_open,
            }
        } else if panel.snapshot.is_reusable {
            crate::widgets::property_panel_visibility::ComponentButtonState::DetachComponent
        } else {
            crate::widgets::property_panel_visibility::ComponentButtonState::Create
        },
        component_props: crate::widgets::property_panel_component_props::PropRowsLayout::of(
            &panel.component_props,
        ),
        variant_rows: crate::widgets::property_panel_variants::VariantRowsLayout::of(
            &panel.variants,
        ),
        slot_rows: crate::widgets::property_panel_slots::SlotRowsLayout::of(&panel.slots),
        flex_layout: caps.flex_layout,
        flex_layout_mode: panel.snapshot.flex_layout,
        layout_justify: panel.snapshot.layout_justify,
        layout_align: panel.snapshot.layout_align,
        size_options: caps.size_options,
        size_fill_width: panel.snapshot.size_fill_width,
        size_fill_height: panel.snapshot.size_fill_height,
        size_hug_width: panel.snapshot.size_hug_width,
        size_hug_height: panel.snapshot.size_hug_height,
        clip_content: panel.snapshot.can_clip_content,
        text: caps.text && panel.snapshot.text.is_some(),
        icon: panel.snapshot.icon.is_some(),
        widget: panel.snapshot.widget.as_ref().map(|w| w.kind),
        widget_checked: panel.snapshot.widget.as_ref().is_some_and(|w| w.checked),
        annotation: panel.snapshot.annotation.as_ref().map(|a| a.kind),
        script: panel
            .snapshot
            .script
            .as_ref()
            .map(crate::widgets::property_panel_script::ScriptRows::of),
        browser: panel.snapshot.browser.as_ref().map(|b| b.pages_allowed),
        image: caps.image && panel.snapshot.is_image_node,
        video: caps.image && panel.snapshot.video.is_some(),
        image_warning: false,
        opacity: caps.opacity,
        compositing: !panel.is_multi,
        corner_radius: panel.snapshot.has_corner_radius,
        corner_per_corner: panel.snapshot.supports_per_corner,
        corner_expand: panel.corner_expand_open,
        corner_smoothing: !panel.is_multi && panel.snapshot.corner_smoothing.is_some(),
        path_fill_rule: panel.snapshot.path_fill_rule,
        polygon_sides: panel.snapshot.polygon_sides.is_some(),
        star_inner: panel.snapshot.star_inner_percent.is_some(),
        ellipse_arc: panel.snapshot.ellipse_arc.is_some(),
        fill: caps.fill,
        stroke: caps.stroke,
        stroke_edit_mode: panel.stroke_edit_mode,
        stroke_mode_popover_open: panel.stroke_mode_popover_open,
        stroke_style_rows: crate::widgets::property_panel_stroke::StrokeStyleRows::of(
            &panel.snapshot,
        ),
        fill_menu: panel.fill_menu_open,
        export_open: panel.export_section_open,
        export_scale_row: panel.export_format.uses_scale(),
        color_variable_count: panel.color_variable_count,
        fill_variable_bound: panel.fill_variable_ref.is_some(),
        stroke_variable_bound: panel.stroke_variable_ref.is_some(),
        effects: caps.effects,
        export: caps.export,
        fill_type: panel.fill_type,
        gradient_stop_count: crate::widgets::property_panel_shader_body::primary_body_items(
            &panel.snapshot,
        ),
        shader_custom: panel.snapshot.shader_custom_available,
        interactions: caps.interactions,
    }
}

/// Minimal `RenderBackend` that counts paint ops + records what was
/// drawn, so paint tests can assert on the output without a real GPU.
#[derive(Default)]
pub(super) struct CountingBackend {
    pub(super) text: usize,
    pub(super) texts: Vec<String>,
    pub(super) round_rects: usize,
    pub(super) linear_gradients: usize,
    pub(super) images: Vec<(Rect, u64, usize)>,
    pub(super) image_modes: Vec<ImageDrawMode>,
    pub(super) image_transforms: Vec<Option<[f32; 6]>>,
    pub(super) image_original_sizes: Vec<Option<[f32; 2]>>,
    pub(super) image_tile_scales: Vec<f32>,
    pub(super) image_decode_edges: Vec<u32>,
    pub(super) image_decode_ready: Option<bool>,
    pub(super) image_resident_ready: Option<bool>,
}
impl crate::RenderBackend for CountingBackend {
    fn begin_frame(&mut self) {}
    fn end_frame(&mut self) {}
    fn fill_rect(&mut self, _: Rect, _: Color) {}
    fn stroke_rect(&mut self, _: Rect, _: Color, _: f32) {}
    fn draw_text(&mut self, layout: &crate::TextLayout, _: Point2D) {
        self.text += 1;
        if let Some(run) = layout.runs().first() {
            self.texts.push(run.content.clone());
        }
    }
    fn clip_rect(&mut self, _: Rect) {}
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: Point2D) {}
    fn stroke_line(&mut self, _: Point2D, _: Point2D, _: Color, _: f32) {}
    fn fill_round_rect(&mut self, _: Rect, _: f32, _: Color) {
        self.round_rects += 1;
    }
    fn fill_round_rect_linear_gradient(
        &mut self,
        rect: Rect,
        radius: f32,
        stops: &[(f32, Color)],
        _: f32,
        opacity: f32,
    ) {
        self.linear_gradients += 1;
        if let Some((_, color)) = stops.first() {
            self.fill_round_rect(rect, radius, color.with_alpha(color.a * opacity));
        }
    }
    fn stroke_round_rect(&mut self, _: Rect, _: f32, _: Color, _: f32) {}
    fn stroke_svg_path(&mut self, _: &str, _: Point2D, _: f32, _: Color, _: f32) {}
    fn image_decoded(&mut self, _: u64, _: &[u8], max_edge_px: u32) -> bool {
        self.image_decode_edges.push(max_edge_px);
        self.image_decode_ready.unwrap_or(true)
    }
    fn image_resident(&mut self, _: u64) -> bool {
        self.image_resident_ready.unwrap_or(true)
    }
    fn draw_image(&mut self, rect: Rect, image_id: u64, encoded: &[u8]) {
        self.images.push((rect, image_id, encoded.len()));
    }
    fn draw_image_with_mode(
        &mut self,
        rect: Rect,
        image_id: u64,
        encoded: &[u8],
        mode: ImageDrawMode,
    ) {
        self.images.push((rect, image_id, encoded.len()));
        self.image_modes.push(mode);
    }
    fn draw_image_with_options_transform_blend_and_tile_scale(
        &mut self,
        rect: Rect,
        image_id: u64,
        encoded: &[u8],
        mode: ImageDrawMode,
        _: ImageAdjustments,
        _: f32,
        _: f32,
        transform: Option<[f32; 6]>,
        _: ImageBlendMode,
        original_size: Option<[f32; 2]>,
        tile_scale: f32,
    ) {
        self.images.push((rect, image_id, encoded.len()));
        self.image_modes.push(mode);
        self.image_transforms.push(transform);
        self.image_original_sizes.push(original_size);
        self.image_tile_scales.push(tile_scale);
    }
    fn resize(&mut self, _: u32, _: u32) {}
    fn dpi_scale(&self) -> f32 {
        1.0
    }
}

/// Paint `panel` into a `CountingBackend` and return (text-ops,
/// round-rect-ops).
pub(super) fn paint_and_count(panel: &PropertyPanel, rect: Rect) -> (usize, usize) {
    let mut backend = CountingBackend::default();
    {
        let mut cx = PaintCx {
            backend: &mut backend,
        };
        panel.paint(&mut cx, rect);
    }
    (backend.text, backend.round_rects)
}

/// Width of `text` at 12 px, the estimate the Motion sweep uses (wider
/// than the 11 px the rows paint at).
pub(crate) fn chrome_width(text: &str) -> f32 {
    text.chars()
        .map(|c| {
            let code = c as u32;
            let combining = matches!(
                code,
                0x0300..=0x036F
                    | 0x0E31
                    | 0x0E34..=0x0E3A
                    | 0x0E47..=0x0E4E
                    | 0x0900..=0x0903
                    | 0x093A..=0x094F
                    | 0x0951..=0x0957
                    | 0x0962..=0x0963
            );
            if combining {
                0.0
            } else if code < 0x0250 {
                0.55
            } else if code < 0x2000 {
                0.62
            } else {
                1.0
            }
        })
        .sum::<f32>()
        * 12.0
}
