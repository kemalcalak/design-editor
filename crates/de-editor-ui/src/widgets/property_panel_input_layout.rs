//! Editable-input rect walker for the property panel.
//!
//! Split from `property_panel_layout.rs` so the action-rect walker
//! and input-rect walker stay under the repository file-size cap.

use crate::widgets::property_panel::{EffectSummary, FillSummary, PropertyPanelAction};
use crate::widgets::property_panel_fill::{fill_row_rects, fill_row_tops};
use crate::widgets::property_panel_inputs::{input_height, pad_x, section_header_height, ROW_GAP};
use crate::widgets::property_panel_layout::VisibleSections;
use crate::widgets::property_panel_stroke::push_stroke_input_rects;
use crate::{Point2D, Rect};
use de_editor_core::{FillType, PropertyFocus};

/// Emit `(GradientStopHex, rect)` + `(GradientStopOffset, rect)`
/// pairs for `stop_count` rows starting at `*y`, advancing `y` past
/// the last row. Geometry mirrors `paint_fill_gradient_body`'s row
/// layout so click targets land on the boxes the user sees.
fn push_gradient_stop_rects(
    rects: &mut Vec<(PropertyFocus, Rect)>,
    x0: f32,
    y: &mut f32,
    usable_w: f32,
    stop_count: usize,
) {
    let pct_w = 56.0;
    let remove_w = if stop_count > 2 { 26.0 } else { 0.0 };
    let remove_gap = if stop_count > 2 { 6.0 } else { 0.0 };
    let hex_w = usable_w - pct_w - 8.0 - remove_w - remove_gap;
    for index in 0..stop_count {
        rects.push((
            PropertyFocus::GradientStopHex(index),
            Rect {
                origin: Point2D::new(x0 + pad_x(), *y),
                size: Point2D::new(hex_w, input_height()),
            },
        ));
        rects.push((
            PropertyFocus::GradientStopOffset(index),
            Rect {
                origin: Point2D::new(x0 + pad_x() + hex_w + 8.0, *y),
                size: Point2D::new(pct_w, input_height()),
            },
        ));
        *y += input_height() + 4.0;
    }
}

/// On-screen rects of every editable input. Same y walk as
/// `action_button_rects` so paint + hit-test stay aligned.
pub fn editable_input_rects(
    panel_rect: Rect,
    visible: VisibleSections,
    fills: &[FillSummary],
    effects: &[EffectSummary],
) -> Vec<(PropertyFocus, Rect)> {
    let x0 = panel_rect.origin.x;
    let w = panel_rect.size.x;
    let usable_w = w - pad_x() * 2.0;
    // Section origins come from the shared walk (#83); Interactions sits
    // below every editable section, so its summary does not matter here.
    let tops = crate::widgets::property_panel_section_tops::section_tops(
        panel_rect.origin.y,
        visible,
        effects,
        fills,
        &crate::widgets::property_panel_interactions::InteractionSummary::default(),
    );
    let mut rects = Vec::new();
    crate::widgets::property_panel_position::push_input_rects(&mut rects, x0, tops.position, w);
    if visible.scale {
        crate::widgets::property_panel_scale::push_scale_input_rects(&mut rects, x0, tops.scale, w);
    }
    if visible.create_component {
        use crate::widgets::property_panel_component_sections as component;
        rects.extend(crate::widgets::property_panel_variants::input_rects(
            visible.variant_rows,
            x0,
            component::variants_top(&visible, tops.component),
            w,
        ));
        rects.extend(crate::widgets::property_panel_component_props::input_rects(
            visible.component_props,
            x0,
            component::rows_top(tops.properties),
            w,
        ));
    }
    crate::widgets::property_panel_flex::push_input_rects(
        &mut rects,
        crate::widgets::property_panel_flex::LayoutShape::of(&visible),
        x0,
        tops.layout,
        w,
    );
    if visible.text {
        crate::widgets::property_panel_text::push_text_input_rects(
            &mut rects, x0, tops.text, usable_w,
        );
    }
    if let Some(kind) = visible.widget {
        crate::widgets::property_panel_widget::push_widget_input_rects(
            &mut rects,
            kind,
            x0,
            tops.widget,
            usable_w,
        );
    }
    if let Some(kind) = visible.annotation {
        crate::widgets::property_panel_annotation::push_annotation_input_rects(
            &mut rects,
            kind,
            x0,
            tops.annotation,
            usable_w,
        );
    }
    if let Some(rows) = visible.script {
        crate::widgets::property_panel_script::push_script_input_rects(
            &mut rects,
            rows,
            x0,
            tops.script,
            usable_w,
        );
    }
    if visible.browser.is_some() {
        crate::widgets::property_panel_browser::push_browser_input_rects(
            &mut rects,
            x0,
            tops.browser,
            usable_w,
        );
    }
    if visible.video {
        crate::widgets::property_panel_video::push_video_input_rects(&mut rects, x0, tops.video, w);
    }
    crate::widgets::property_panel_appearance::push_input_rects(
        &mut rects,
        &visible,
        x0,
        tops.appearance,
        w,
    );
    if visible.fill {
        let first_row_y = tops.fill + section_header_height();
        for (fi, fill, row_y) in fill_row_tops(fills, first_row_y, visible.gradient_stop_count) {
            let is_primary = fi == 0;
            let fill_type = fill.fill_type;
            // The row: opacity, plus the hex for a solid fill. A
            // variable-bound primary fill shows the variable's name, not
            // an editable hex.
            let row = fill_row_rects(x0, row_y, w, visible.fill_row_shows_variable(fi));
            rects.push((PropertyFocus::FillOpacity(fi), row.opacity));
            if fill_type == FillType::Solid && visible.fill_hex_editable(fi) {
                rects.push((PropertyFocus::FillHex(fi), row.value));
            }
            let y = row_y + input_height() + ROW_GAP;
            match fill_type {
                // Gradient / image bodies only paint editable inputs for
                // the primary fill (they key off `fills[0]`).
                // Linear / Angular: the Angle row above the stops; Radial:
                // the stops alone.
                FillType::LinearGradient | FillType::RadialGradient | FillType::AngularGradient
                    if is_primary =>
                {
                    let mut stop_y = y + section_header_height();
                    if fill_type.has_angle() {
                        rects.push((
                            PropertyFocus::GradientAngle,
                            Rect {
                                origin: Point2D::new(x0 + pad_x(), y),
                                size: Point2D::new(usable_w, input_height()),
                            },
                        ));
                        stop_y += input_height() + 6.0;
                    }
                    push_gradient_stop_rects(
                        &mut rects,
                        x0,
                        &mut stop_y,
                        usable_w,
                        visible.gradient_stop_count,
                    );
                }
                // The uniform rows' number fields (#164).
                FillType::Shader if is_primary => {
                    crate::widgets::property_panel_fill_mesh_shader::push_shader_input_rects(
                        &mut rects,
                        fill.shader.as_ref(),
                        x0,
                        y,
                        w,
                    );
                }
                // Solid edits on the row itself; the mesh vertex grid opens
                // the colour picker instead of focusing an input.
                FillType::Solid
                | FillType::LinearGradient
                | FillType::RadialGradient
                | FillType::AngularGradient
                | FillType::MeshGradient
                | FillType::Shader
                | FillType::Image => {}
            }
        }
    }
    if visible.stroke {
        push_stroke_input_rects(&mut rects, &visible, x0, tops.stroke, w);
    }
    if visible.effects {
        let mut y = tops.effects + section_header_height();
        for (index, effect) in effects.iter().enumerate() {
            let row = crate::widgets::property_panel_effects::effect_row_rects(x0, y, w);
            if effect.kind.has_amount() {
                rects.push((PropertyFocus::EffectRadius(index), row.value));
            }
            if let Some(body) = effect.shader.as_ref() {
                crate::widgets::property_panel_shader_body::push_input_rects(
                    &mut rects,
                    de_editor_core::ShaderTarget::Effect(index),
                    body,
                    x0,
                    crate::widgets::property_panel_effects::effect_body_y(y),
                    w,
                );
            }
            y += crate::widgets::property_panel_effects::effect_block_height(effect);
        }
    }
    rects
}

/// Push the Fill section's action rects — header "+" (and fill-rule
/// segments), each row's swatch / colour-variable / `⋯` targets, the
/// primary fill's gradient-stop or image affordances, and the open
/// `⋯` menu's rows — for the section starting at `y`. Split out of
/// `action_button_rects_with_fill_picker` for the 800-line cap.
pub(crate) fn push_fill_action_rects(
    out: &mut Vec<(PropertyPanelAction, Rect)>,
    panel_rect: Rect,
    visible: VisibleSections,
    fills: &[FillSummary],
    y: f32,
) {
    let x0 = panel_rect.origin.x;
    let w = panel_rect.size.x;
    let usable_w = w - pad_x() * 2.0;
    // Header "+" appends a fill (TS-style stacked list).
    out.push((
        PropertyPanelAction::AddFill,
        crate::widgets::property_panel_inputs::section_add_target(x0, y, w),
    ));
    if visible.path_fill_rule.is_some() {
        for (rule, rect) in crate::widgets::property_panel_fill::fill_rule_segment_rects(x0, y, w) {
            out.push((PropertyPanelAction::SetFillRule(rule), rect));
        }
    }
    let primary_stop_count = visible.gradient_stop_count;
    // One row per fill — the same row tops paint steps through.
    let mut menu = None;
    for (fi, fill, row_y) in fill_row_tops(fills, y + section_header_height(), primary_stop_count) {
        let is_primary = fi == 0;
        let fill_type = fill.fill_type;
        let row = fill_row_rects(x0, row_y, w, visible.fill_row_shows_variable(fi));
        // The swatch opens the colour picker for a solid fill (the hex
        // focus hit-test runs after this, so a swatch click opens the
        // picker instead of focusing). The primary fill's picker drives
        // the colour-variable subsystem; other fills bind their own.
        if fill_type == FillType::Solid && visible.fill_hex_editable(fi) {
            let open = if is_primary {
                PropertyPanelAction::OpenColorPicker(de_editor_core::ColorTarget::Fill)
            } else {
                PropertyPanelAction::OpenFillColorPicker(fi)
            };
            out.push((open, row.swatch_hit));
        }
        let bound = fi == 0 && fill_type == FillType::Solid && visible.fill_variable_bound;
        if let Some(rect) = row.variable.or_else(|| bound.then(|| row.token())) {
            out.push((
                PropertyPanelAction::ToggleColorVariablePicker(de_editor_core::ColorTarget::Fill),
                rect,
            ));
        }
        out.push((PropertyPanelAction::ToggleFillMenu(fi), row.menu));
        out.push((PropertyPanelAction::RemoveFill(fi), row.remove));
        if visible.fill_menu == Some(fi) {
            menu = Some((fi, row.menu));
        }
        let y = row_y + input_height() + ROW_GAP; // the body, under the row
        match fill_type {
            // Gradient / image bodies key off the primary fill, so only
            // the primary fill emits their action rects (other fills are
            // retyped from their `⋯` menu).
            FillType::Image if is_primary => {
                out.push((
                    PropertyPanelAction::ToggleImageFillPopover,
                    Rect {
                        origin: Point2D::new(x0 + pad_x(), y),
                        size: Point2D::new(usable_w, input_height()),
                    },
                ));
            }
            FillType::LinearGradient | FillType::RadialGradient | FillType::AngularGradient
                if is_primary =>
            {
                let mut stop_y = y;
                if fill_type.has_angle() {
                    stop_y += input_height() + 6.0; // Angle row above the stops header.
                }
                out.push((
                    PropertyPanelAction::AddGradientStop,
                    crate::widgets::property_panel_inputs::section_add_target(x0, stop_y, w),
                ));
                stop_y += section_header_height(); // 色标 header
                for index in 0..visible.gradient_stop_count {
                    out.push((
                        PropertyPanelAction::OpenColorPicker(
                            de_editor_core::ColorTarget::GradientStop(index),
                        ),
                        Rect {
                            origin: Point2D::new(x0 + pad_x(), stop_y),
                            size: Point2D::new(
                                crate::widgets::property_panel_inputs::color_swatch_action_width(),
                                input_height(),
                            ),
                        },
                    ));
                    if visible.gradient_stop_count > 2 {
                        out.push((
                            PropertyPanelAction::RemoveGradientStop(index),
                            Rect {
                                origin: Point2D::new(x0 + w - pad_x() - 22.0, stop_y),
                                size: Point2D::new(28.0, input_height()),
                            },
                        ));
                    }
                    stop_y += input_height() + 4.0;
                }
            }
            FillType::MeshGradient | FillType::Shader if is_primary => {
                crate::widgets::property_panel_fill_mesh_shader::push_mesh_shader_action_rects(
                    out,
                    fill_type,
                    x0,
                    y,
                    w,
                    visible.gradient_stop_count,
                    visible.shader_custom,
                    fill.shader.as_ref(),
                );
            }
            // Solid acts on the row itself; a non-primary fill has no body.
            FillType::Solid
            | FillType::LinearGradient
            | FillType::RadialGradient
            | FillType::AngularGradient
            | FillType::MeshGradient
            | FillType::Shader
            | FillType::Image => {}
        }
    }
    // The open `⋯` menu overlays the rows below it, so its targets go
    // after every row; `hit_test_action` also checks them first.
    if let Some((index, button)) = menu {
        crate::widgets::property_panel_fill_menu::push_fill_menu_action_rects(
            out,
            index,
            fills.len(),
            button,
            w,
        );
    }
}
