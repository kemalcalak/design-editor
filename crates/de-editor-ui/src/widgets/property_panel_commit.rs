//! PropertyPanel draft lifecycle — both ends of it.
//!
//! * `property_focus_initial` seeds the shared `property_input` draft
//!   from the panel snapshot when a row takes focus.
//! * `commit_*_focus` is the blur / Enter path that turns that draft
//!   back into a document write.
//!
//! Both hosts carried byte-identical copies of all three in
//! `widget_host/property_input_dispatch.rs` / `press_helpers.rs`. They
//! are pure work over the panel's `PropertyFocus` vocabulary, the
//! `PropertyPanel` snapshot, and this crate's hex / number helpers, so
//! they live here; the hosts keep only the surrounding glue (the
//! variables-panel commits that run first, and `mark_dirty`).
//!
//! Keeping seed and commit in one module is deliberate: several rows
//! rely on the two agreeing (e.g. `StrokeHex` seeds exactly the colour
//! the swatch paints so focusing an unset stroke doesn't flip it to
//! `#000000`), and that invariant is easiest to hold when both halves
//! are read side by side.

use de_editor_core::{EditorState, PropertyFocus};
use jian_ops_schema::node::PenNode;

use crate::util::{
    color_to_hex, color_to_hex_with_alpha, format_panel_number, format_panel_number_roundtrip,
    parse_hex_color,
};
use crate::widgets::{property_panel_corner, property_panel_fill, PropertyPanel};
use crate::Color;

/// Seed the property-input draft from the panel snapshot for the
/// freshly-focused `PropertyFocus` row.
pub fn property_focus_initial(focus: PropertyFocus, panel: &PropertyPanel) -> String {
    use PropertyFocus as F;
    if let Some(draft) = crate::widgets::property_panel_scale::scale_focus_initial(
        focus,
        panel.snapshot.scale.as_ref(),
    ) {
        return draft;
    }
    match focus {
        F::PageBackgroundHex => panel.page_background.clone().unwrap_or_default(),
        F::PositionX => panel.snapshot.x.to_string(),
        F::PositionY => panel.snapshot.y.to_string(),
        F::SizeW => panel.snapshot.width.to_string(),
        F::SizeH => panel.snapshot.height.to_string(),
        F::LayoutGap => format_panel_number(panel.snapshot.layout_gap),
        F::Padding => panel.snapshot.layout_padding.shorthand(),
        F::LayoutRowGap => format_panel_number(panel.snapshot.layout_grid.row_gap),
        F::GridColumns => panel.snapshot.layout_grid.columns.clone(),
        F::GridRows => panel.snapshot.layout_grid.rows.clone(),
        F::Rotation => (panel.snapshot.rotation_deg.round() as i32).to_string(),
        F::PositionR => {
            if property_panel_corner::radii_are_uniform(panel.snapshot.corner_radii) {
                (panel.snapshot.corner_radius.round() as i32).to_string()
            } else {
                String::new()
            }
        }
        F::CornerTL | F::CornerTR | F::CornerBL | F::CornerBR => {
            property_panel_corner::value_for_focus(panel.snapshot.corner_radii, focus)
                .map(format_panel_number)
                .unwrap_or_else(|| "0".to_string())
        }
        F::CornerSmoothing => {
            let smoothing = panel.snapshot.corner_smoothing.unwrap_or(0.0);
            ((smoothing * 100.0).round() as i32).to_string()
        }
        F::TransitionDuration => panel
            .snapshot
            .interactions
            .transition
            .map(|transition| transition.duration_ms.to_string())
            .unwrap_or_default(),
        F::InteractionUrl(trigger) => panel
            .snapshot
            .interactions
            .open_url(trigger)
            .unwrap_or_default(),
        F::VariantText(index) => {
            crate::widgets::property_panel_variants::initial_text(&panel.variants, index)
        }
        F::OverlayBackground(trigger) => panel
            .snapshot
            .interactions
            .overlay_background(trigger)
            .unwrap_or_default(),
        F::ComponentProp(index) => match &panel.component_props {
            de_editor_core::component_props::PanelProperties::Master(rows) => rows
                .get(index)
                .map(|row| row.name.clone())
                .unwrap_or_default(),
            props => props
                .row(index)
                .map(|row| row.display())
                .unwrap_or_default(),
        },
        F::MotionValue { index, field } | F::MotionColor { index, field } => {
            match panel.snapshot.interactions.motion.get(index) {
                Some(crate::widgets::property_panel_motion::MotionSummary::Simple(simple)) => {
                    crate::widgets::property_panel_motion::field_value(simple, field)
                }
                _ => String::new(),
            }
        }
        F::ShaderUniform {
            target,
            index,
            component,
        } => crate::widgets::property_panel_shader_body::body_for(&panel.snapshot, target)
            .and_then(|body| {
                crate::widgets::property_panel_shader_body::field_value(body, index, component)
            })
            .unwrap_or_default(),
        F::EffectRadius(index) => panel
            .snapshot
            .effects
            .get(index)
            .map(|effect| format_panel_number(effect.blur))
            .unwrap_or_else(|| "0".to_string()),
        F::Opacity => format_panel_number(panel.snapshot.opacity_percent),
        F::PolygonSides => panel.snapshot.polygon_sides.unwrap_or(3).to_string(),
        F::StarInnerRadius => format_panel_number(panel.snapshot.star_inner_percent.unwrap_or(
            de_editor_core::star_shape::inner_radius_to_percent(
                de_editor_core::star_shape::STAR_DEFAULT_INNER_RADIUS,
            ),
        )),
        F::EllipseStart => format_panel_number(
            panel
                .snapshot
                .ellipse_arc
                .map(|a| a.start_deg)
                .unwrap_or(0.0),
        ),
        F::EllipseSweep => format_panel_number(
            panel
                .snapshot
                .ellipse_arc
                .map(|a| a.sweep_deg)
                .unwrap_or(360.0),
        ),
        F::EllipseInnerRadius => format_panel_number(
            panel
                .snapshot
                .ellipse_arc
                .map(|a| a.inner_percent)
                .unwrap_or(0.0),
        ),
        F::FontSize => panel
            .snapshot
            .text
            .as_ref()
            .map(|t| format_panel_number(t.font_size))
            .unwrap_or_else(|| "16".to_string()),
        F::FontWeight => panel
            .snapshot
            .text
            .as_ref()
            .map(|t| t.font_weight.to_string())
            .unwrap_or_else(|| "400".to_string()),
        F::LineHeight => panel
            .snapshot
            .text
            .as_ref()
            .map(|t| format_panel_number(t.line_height_percent))
            .unwrap_or_else(|| "120".to_string()),
        F::LetterSpacing => panel
            .snapshot
            .text
            .as_ref()
            .map(|t| format_panel_number(t.letter_spacing))
            .unwrap_or_else(|| "0".to_string()),
        // Widget-section fields — seed the input draft from the selected
        // widget's current value so editing starts from it.
        F::WidgetPlaceholder => widget_text(panel, |w| &w.placeholder),
        F::WidgetValue => widget_text(panel, |w| &w.value),
        F::WidgetLabel => widget_text(panel, |w| &w.label),
        F::WidgetLeadingIcon => widget_text(panel, |w| &w.leading_icon),
        F::WidgetTrailingIcon => widget_text(panel, |w| &w.trailing_icon),
        F::WidgetBindKey => widget_text(panel, |w| &w.bind_key),
        F::AnnotationContent => panel
            .snapshot
            .annotation
            .as_ref()
            .map(|a| a.content.clone())
            .unwrap_or_default(),
        F::AnnotationModel => panel
            .snapshot
            .annotation
            .as_ref()
            .map(|a| a.model.clone())
            .unwrap_or_default(),
        F::ScriptInput(index) => panel
            .snapshot
            .script
            .as_ref()
            .and_then(|s| s.rows.get(index))
            .map(|row| row.value.clone())
            .unwrap_or_default(),
        F::BrowserUrl => browser_text(panel, |b| b.url.clone()),
        F::BrowserZoom => browser_text(panel, |b| format_panel_number(b.zoom_percent as f32)),
        F::BrowserScrollX => browser_text(panel, |b| format_panel_number(b.scroll_x as f32)),
        F::BrowserScrollY => browser_text(panel, |b| format_panel_number(b.scroll_y as f32)),
        F::VideoSrc => panel
            .snapshot
            .video
            .as_ref()
            .map(|video| video.src.clone())
            .unwrap_or_default(),
        F::WidgetMin => widget_text(panel, |w| &w.min),
        F::WidgetMax => widget_text(panel, |w| &w.max),
        F::WidgetStep => widget_text(panel, |w| &w.step),
        F::FillOpacity(index) => {
            let opacity = panel
                .snapshot
                .fills
                .get(index)
                .map(|f| f.opacity)
                .unwrap_or(panel.snapshot.fill_opacity);
            ((opacity * 100.0).round() as i32).to_string()
        }
        F::ImageTileScale => panel
            .snapshot
            .image_fill
            .as_ref()
            .and_then(|image| image.tile_scale)
            .map(format_panel_number_roundtrip)
            .unwrap_or_else(|| "1".to_string()),
        F::FillHex(index) => panel
            .snapshot
            .fills
            .get(index)
            .map(|f| f.color)
            .or(panel.snapshot.fill)
            .map(color_to_hex_with_alpha)
            .unwrap_or_else(|| "#FFFFFF".to_string()),
        // Seed the SAME color the stroke swatch paints (the real stroke
        // when set, else the slate placeholder) so clicking the hex input
        // doesn't flip it to #000000.
        F::StrokeHex => color_to_hex(panel.snapshot.stroke_swatch_color()),
        // Seed the SAME width the inline input paints (0 when unset, and
        // un-rounded) so clicking in never changes the displayed value —
        // mirrors the `stroke_swatch_color` seed-matches-paint invariant.
        F::StrokeWidth => {
            format_panel_number(panel.snapshot.stroke.map(|s| s.width).unwrap_or(0.0))
        }
        F::StrokeTopWidth | F::StrokeRightWidth | F::StrokeBottomWidth | F::StrokeLeftWidth => {
            panel
                .snapshot
                .stroke_side_width_for(focus)
                .map(format_panel_number)
                .unwrap_or_else(|| "0".to_string())
        }
        // The effective limit the field paints (absent = 4).
        F::StrokeMiterLimit => format_panel_number(
            panel
                .snapshot
                .stroke_style
                .as_ref()
                .map(|style| style.miter_limit)
                .unwrap_or(de_editor_core::fills::DEFAULT_MITER_LIMIT),
        ),
        F::GradientAngle => {
            let a = panel.snapshot.gradient_angle.unwrap_or(0.0);
            if a.fract() == 0.0 {
                format!("{}", a as i32)
            } else {
                format!("{a}")
            }
        }
        F::GradientStopHex(i) => panel
            .snapshot
            .gradient_stops
            .get(i)
            // Strip alpha so the input pill matches what paint shows.
            // Per-stop transparency rides through commit invisibly.
            .map(|s| property_panel_fill::stop_hex_rgb_only(&s.hex))
            .unwrap_or_else(|| "#000000".to_string()),
        F::GradientStopOffset(i) => panel
            .snapshot
            .gradient_stops
            .get(i)
            .map(|s| ((s.offset * 100.0).round() as i32).to_string())
            .unwrap_or_else(|| "0".to_string()),
        // Seeded above while the Scale section shows (#394).
        F::ScaleFactor | F::ScaleWidth | F::ScaleHeight => String::new(),
    }
}

/// Read one text field off the selected widget's snapshot, defaulting to
/// the empty draft when the selection carries no widget section.
fn widget_text<F>(panel: &PropertyPanel, field: F) -> String
where
    F: FnOnce(&crate::widgets::property_panel_snapshot::WidgetSummary) -> &String,
{
    panel
        .snapshot
        .widget
        .as_ref()
        .map(|w| field(w).clone())
        .unwrap_or_default()
}

/// Read one field off the selected browser's snapshot (#20), defaulting
/// to the empty draft when the selection is not a browser.
fn browser_text<F>(panel: &PropertyPanel, field: F) -> String
where
    F: FnOnce(&crate::widgets::property_panel_browser::BrowserSummary) -> String,
{
    panel
        .snapshot
        .browser
        .as_ref()
        .map(field)
        .unwrap_or_default()
}

/// Commit a pending effect-parameter edit (the Effects section's
/// editable value box). Parses the shared draft and writes it via
/// `SetEffectParam`; a non-numeric draft is discarded. Returns `true`
/// when a focus was taken, i.e. the host should mark dirty.
pub fn commit_effect_param_focus(state: &mut EditorState) -> bool {
    let Some(focus) = state.editor_ui.effect_param_focus.take() else {
        return false;
    };
    state.ui.property_draft_select_all = false;
    let draft = state.ui.property_input.text().to_owned();
    state.ui.property_input.set_text("");
    state.ui.property_input_draft.clear();
    state.ui.property_caret_pos = 0;
    if let Ok(value) = draft.trim().parse::<f32>() {
        if value.is_finite() {
            let id = state.selection.anchor.clone();
            if id.is_real() {
                // Instance-write redirect (GAP #10) — see
                // `apply_property_action` for the choke-point note.
                let instance_scope = state.begin_instance_write_for_anchor();
                state.commit_history();
                let _ = state.apply(de_editor_core::EditorCommand::SetEffectParam {
                    node_id: id,
                    index: focus.effect as u32,
                    field: focus.field,
                    value,
                });
                if let Some(scope) = instance_scope {
                    state.finish_instance_write(scope);
                }
            }
        }
    }
    true
}

/// Commit the focused property input. Returns `true` when a focus was
/// taken, i.e. the host should mark dirty.
///
/// The caller commits the variables-panel header / row drafts and the
/// effect-param draft first — those live host-side because they route
/// through host-owned panel state.
pub fn commit_property_focus(state: &mut EditorState) -> bool {
    let Some(focus) = state.ui.property_focus.take() else {
        return false;
    };
    state.ui.property_draft_select_all = false;
    let draft = state.ui.property_input.text().to_owned();
    state.ui.property_input.set_text("");
    state.ui.property_input_draft.clear();
    state.ui.property_caret_pos = 0;
    if state.ui.property_seed.take() == Some((focus, draft.clone())) {
        return true;
    }
    if let PropertyFocus::VariantText(index) = focus {
        // Set renames (#368) write the set as their own undo step.
        let _ = state.commit_selected_variant_text(index, &draft);
        return true;
    }
    if let PropertyFocus::ComponentProp(index) = focus {
        // Component properties (#367) write the real instance or master
        // as their own undo step, like the instance lifecycle actions:
        // never through the instance-write redirect below.
        let _ = state.commit_selected_prop_text(index, &draft);
        return true;
    }
    // Instance-write redirect (GAP #10) — see `apply_property_action`
    // for the choke-point note.
    let before = state.snapshot_for_history();
    let instance_scope = state.begin_instance_write_for_anchor();
    match focus {
        PropertyFocus::PageBackgroundHex => {
            let authored = draft.trim();
            // A page with no authored background seeds an empty draft.
            // Empty/unchanged blur is deliberately a no-op; clearing is
            // an explicit panel action so focus alone cannot inflate an
            // old document with a new background field.
            if state.active_page_background_color() != Some(authored) {
                if let Some(hex) = normalized_page_background_hex(authored) {
                    let _ = state.set_active_page_background_color(Some(hex));
                }
            }
        }
        PropertyFocus::ImageTileScale => {
            if let Ok(value) = draft.trim().parse::<f32>() {
                let _ = state.set_selected_image_tile_scale(value);
            }
        }
        PropertyFocus::FillHex(index) => {
            let stripped = draft.trim().trim_start_matches('#');
            if !stripped.is_empty() {
                if let Some(color) = parse_hex_color(draft.trim()) {
                    let hex = color_to_hex_with_alpha(color);
                    // The primary fill (index 0) keeps `set_selected_color`
                    // (prepends a solid + colour-variable-aware); a
                    // non-primary row writes its own solid fill by index.
                    if index == 0 {
                        let _ = state.set_selected_color(true, &hex);
                    } else {
                        let _ = state.set_selected_fill_hex_at(index, &hex);
                    }
                }
            }
        }
        PropertyFocus::StrokeHex => {
            let stripped = draft.trim().trim_start_matches('#');
            if !stripped.is_empty() {
                if let Some(color) = parse_hex_color(draft.trim()) {
                    let _ = state.set_selected_color(false, &color_to_hex(color));
                }
            }
        }
        PropertyFocus::GradientStopHex(index) => {
            let stripped = draft.trim().trim_start_matches('#');
            if !stripped.is_empty() {
                if let Some(color) = parse_hex_color(draft.trim()) {
                    // The input pill never paints alpha digits, so
                    // re-attach the stop's existing alpha here — a
                    // transparent stop must stay transparent after the
                    // user edits its RGB.
                    let existing_alpha = state
                        .selected_node()
                        .and_then(|n| current_stop_alpha(n, index))
                        .unwrap_or(1.0);
                    let with_alpha = Color {
                        r: color.r,
                        g: color.g,
                        b: color.b,
                        a: existing_alpha,
                    };
                    let _ = state.set_selected_gradient_stop_hex(
                        index,
                        &color_to_hex_with_alpha(with_alpha),
                    );
                }
            }
        }
        PropertyFocus::WidgetPlaceholder => {
            let _ = state.set_selected_widget_text(
                de_editor_core::WidgetTextField::Placeholder,
                draft.trim(),
            );
        }
        PropertyFocus::WidgetValue => {
            let _ = state
                .set_selected_widget_text(de_editor_core::WidgetTextField::Value, draft.trim());
        }
        PropertyFocus::WidgetLabel => {
            let _ = state
                .set_selected_widget_text(de_editor_core::WidgetTextField::Label, draft.trim());
        }
        PropertyFocus::WidgetLeadingIcon => {
            let _ = state.set_selected_widget_text(
                de_editor_core::WidgetTextField::LeadingIcon,
                draft.trim(),
            );
        }
        PropertyFocus::WidgetTrailingIcon => {
            let _ = state.set_selected_widget_text(
                de_editor_core::WidgetTextField::TrailingIcon,
                draft.trim(),
            );
        }
        PropertyFocus::WidgetBindKey => {
            let _ = state.set_selected_widget_bind_value(draft.trim());
        }
        PropertyFocus::VideoSrc => {
            let _ = state.set_selected_video_src(draft.trim());
        }
        // Content keeps its spaces; only the model is trimmed.
        PropertyFocus::AnnotationContent => {
            let _ = state.set_selected_annotation_content(&draft);
        }
        PropertyFocus::AnnotationModel => {
            let _ = state.set_selected_annotation_model(&draft);
        }
        PropertyFocus::ScriptInput(index) => {
            let _ = state.commit_selected_script_input(index, &draft);
        }
        PropertyFocus::BrowserUrl => {
            let _ = state.set_selected_browser_url(&draft);
        }
        PropertyFocus::BrowserZoom => {
            if let Ok(percent) = draft.trim().parse::<f64>() {
                let _ = state.set_selected_browser_zoom(percent / 100.0);
            }
        }
        PropertyFocus::BrowserScrollX | PropertyFocus::BrowserScrollY => {
            if let Ok(value) = draft.trim().parse::<f64>() {
                let x = (focus == PropertyFocus::BrowserScrollX).then_some(value);
                let y = (focus == PropertyFocus::BrowserScrollY).then_some(value);
                let _ = state.set_selected_browser_scroll(x, y);
            }
        }
        PropertyFocus::Padding => {
            let _ = state.commit_padding_shorthand(&draft);
        }
        PropertyFocus::GridColumns | PropertyFocus::GridRows => {
            let _ = state.commit_grid_tracks(focus == PropertyFocus::GridRows, &draft);
        }
        // Parsed as f64 so an untouched value writes back unchanged
        // (the generic f32 path would turn 0.8 into 0.800000011920929).
        PropertyFocus::MotionValue { index, field } => {
            if let Ok(value) = draft.trim().parse::<f64>() {
                let _ = state.set_selected_animation_value(index, field, value);
            }
        }
        PropertyFocus::MotionColor { index, field } => {
            let _ = state.set_selected_animation_color(index, field, draft.trim());
        }
        PropertyFocus::TransitionDuration => {
            if let Ok(value) = draft.trim().parse::<f64>() {
                let _ = state.set_selected_transition_duration(value);
            }
        }
        PropertyFocus::InteractionUrl(trigger) => {
            let _ = state.set_selected_interaction_url(trigger, draft.trim());
        }
        PropertyFocus::OverlayBackground(trigger) => {
            let edit = de_editor_core::overlay_edit::OverlayOptionEdit::BackgroundHex(
                draft.trim().to_owned(),
            );
            let _ = state.set_selected_overlay_option(trigger, &edit);
        }
        _ => {
            if let Ok(value) = draft.trim().parse::<f32>() {
                let _ = state.commit_property_edit(focus, value);
            }
        }
    }
    if let Some(scope) = instance_scope {
        state.finish_instance_write(scope);
    }
    if state.snapshot_for_history() != before {
        state.history_push_past(before);
    }
    true
}

/// Read the live alpha of gradient stop `index` on `node`, parsed out
/// of the canonical hex (8-char `#RRGGBBAA`). `None` when the first
/// fill isn't a gradient or the stop hex omits alpha — the caller
/// defaults to `1.0` in that case so opaque stops stay opaque through
/// an RGB edit.
pub fn current_stop_alpha(node: &PenNode, index: usize) -> Option<f32> {
    use jian_ops_schema::style::PenFill;
    let first = de_editor_core::fills::node_fills(node).and_then(|f| f.first())?;
    let stops = match first {
        PenFill::LinearGradient(b) => &b.stops,
        PenFill::RadialGradient(b) => &b.stops,
        PenFill::AngularGradient(b) => &b.stops,
        _ => return None,
    };
    let hex = &stops.get(index)?.color;
    Some(de_editor_core::parse_hex_alpha(hex))
}

/// Validate and canonicalize an authored page colour without routing it
/// through the RGB-only helper (which would discard an imported alpha
/// byte).
fn normalized_page_background_hex(value: &str) -> Option<String> {
    let digits = value.strip_prefix('#')?;
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("#{}", digits.to_ascii_uppercase()))
}
