//! Focused tests for icon/size behavior that is easier to keep
//! separate from the broad property-panel snapshot suite.

use super::property_panel::{PropertyPanel, PropertyPanelAction, SectionCapabilities};
use super::property_panel_sections as sections;
use crate::{Point2D, Rect};
use de_editor_core::{EditorState, NodeId};

fn state_from(src: &str) -> EditorState {
    let doc = jian_ops_schema::load_str(src)
        .expect("property-panel fixture parses")
        .value;
    EditorState::from_document(doc)
}

fn visible_for(panel: &PropertyPanel) -> sections::VisibleSections {
    let caps = SectionCapabilities::for_kind(&panel.snapshot.kind_variant);
    sections::VisibleSections {
        scale: false,
        create_component: caps.create_component && panel.snapshot.can_create_component,
        component_button: crate::widgets::property_panel_visibility::ComponentButtonState::Create,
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

#[test]
fn text_size_section_does_not_emit_clip_content_action() {
    let mut state = EditorState::sample();
    state.set_single_selection(NodeId::new("n11"));
    let panel = PropertyPanel::for_selection(&state).expect("text panel");
    let rect = Rect {
        origin: Point2D::new(0.0, 0.0),
        size: Point2D::new(280.0, 1200.0),
    };

    let actions = sections::action_button_rects_with_fill_picker(
        rect,
        visible_for(&panel),
        &panel.snapshot.effects,
        &panel.snapshot.fills,
        &panel.snapshot.interactions,
        false,
        0,
        false,
        false,
        false,
        false,
        false,
    );

    assert!(
        actions
            .iter()
            .all(|(action, _)| !matches!(action, PropertyPanelAction::ToggleSizeClipContent)),
        "Text nodes do not support clipContent, so the panel must not expose a dead checkbox"
    );
}

#[test]
fn icon_font_selection_exposes_icon_picker_action() {
    let mut state = state_from(
        r##"{ "version": "1.0.0", "children": [
              {"type":"icon_font","id":"icon","name":"Search",
               "x":40,"y":40,"width":24,"height":24,
               "iconFontName":"search","iconFontFamily":"lucide"}
        ]}"##,
    );
    state.set_single_selection(NodeId::new("icon"));
    let panel = PropertyPanel::for_selection(&state).expect("icon panel");
    let rect = Rect {
        origin: Point2D::new(0.0, 0.0),
        size: Point2D::new(280.0, 1200.0),
    };

    let action_rect = sections::action_button_rects_with_fill_picker(
        rect,
        visible_for(&panel),
        &panel.snapshot.effects,
        &panel.snapshot.fills,
        &panel.snapshot.interactions,
        false,
        0,
        false,
        false,
        false,
        false,
        false,
    )
    .into_iter()
    .find(|(action, _)| matches!(action, PropertyPanelAction::OpenSelectedIconPicker))
    .map(|(_, r)| r)
    .expect("icon section emits picker action");
    let center = Point2D::new(
        action_rect.origin.x + action_rect.size.x / 2.0,
        action_rect.origin.y + action_rect.size.y / 2.0,
    );

    assert_eq!(
        panel.hit_test_action(rect, center),
        Some(PropertyPanelAction::OpenSelectedIconPicker)
    );
}
