//! `PropertyPanel` hit-testing — action dispatch, focusable input
//! rows, hover indices, and the popover-priority ladder that lets
//! floating surfaces win over the scrolling panel body.
//!
//! Split out of `property_panel.rs` to keep both files under the
//! design-editor 800-line cap.

use super::{EffectAddMenuHit, PropertyPanel, PropertyPanelAction};
use crate::widgets::property_panel_interactions::InteractionMenuHit;
use crate::widgets::property_panel_sections as sections;
use crate::{Point2D, Rect};
use de_editor_core::PropertyFocus;
use jian_widgets::components::select::SelectHit;

impl PropertyPanel {
    /// Map a physical surface point over the Code tab to its hover state.
    /// The panel-owned Codegen snapshot already carries logical scroll offsets.
    pub(crate) fn code_hover_at(
        &self,
        panel_rect: Rect,
        point: Point2D,
    ) -> (
        Option<de_editor_core::codegen::Framework>,
        Option<de_editor_core::codegen::CodegenHover>,
    ) {
        let _density = self.density_scope();
        if !matches!(self.tab, de_editor_core::PropertyTab::Code) {
            return (None, None);
        }
        crate::widgets::property_panel_code::code_hover_at_with_locale_for_touch(
            panel_rect,
            &self.codegen,
            point,
            self.locale,
        )
    }

    /// Map a physical surface point inside the generated-code preview to a
    /// byte offset. Hosts use this for caret placement and selection drags.
    pub fn code_text_offset_at(&self, panel_rect: Rect, point: Point2D) -> Option<usize> {
        let _density = self.density_scope();
        if !matches!(self.tab, de_editor_core::PropertyTab::Code) {
            return None;
        }
        crate::widgets::property_panel_code::code_text_offset_at(panel_rect, &self.codegen, point)
    }

    /// Hit-test the flex / size buttons + checkboxes. Returns the
    /// action the host should dispatch, or `None` if the cursor
    /// missed every clickable shape. Called AFTER `hit_test` so
    /// text inputs win over the action rects they overlap with.
    pub fn hit_test_action(&self, panel_rect: Rect, point: Point2D) -> Option<PropertyPanelAction> {
        let _density = self.density_scope();
        self.hit_test_action_logical(panel_rect, point)
    }

    fn hit_test_action_logical(
        &self,
        panel_rect: Rect,
        point: Point2D,
    ) -> Option<PropertyPanelAction> {
        let _density = self.density_scope();
        // Header — the Code view's close button, incl. multi-select.
        if let Some(tab) =
            crate::widgets::property_panel_header::header_hit(self.tab, panel_rect, point)
        {
            return Some(PropertyPanelAction::SetPropertyTab(tab));
        }
        if self.header_create_component()
            && crate::widgets::property_panel_header::create_component_rect(panel_rect)
                .contains(point)
        {
            return Some(PropertyPanelAction::CreateComponent);
        }
        if self.is_multi {
            // Multi-select inputs / toggles are inert in v1; Combine as
            // variants (#368) is the one action on several masters.
            let visible = self.visible_sections();
            let scrolled = self.scrolled_rect(panel_rect);
            let top = crate::widgets::property_panel_variants::rows_top(
                &visible,
                scrolled.origin.y + crate::widgets::property_panel_inputs::panel_header_height(),
            );
            return crate::widgets::property_panel_variants::action_rects(
                visible.variant_rows,
                scrolled.origin.x,
                top,
                scrolled.size.x,
            )
            .into_iter()
            .find(|(_, rect)| rect.contains(point))
            .map(|(action, _)| action);
        }
        if matches!(self.tab, de_editor_core::PropertyTab::Code) {
            return crate::widgets::property_panel_code::code_action_hit_with_locale_for_touch(
                panel_rect,
                &self.codegen,
                point,
                self.locale,
            );
        }
        if self.page_only {
            return self.page_action_at(panel_rect, point);
        }
        if self.image_fill_popover_open {
            if let Some(action) = sections::image_fill_popover_action_at(
                self.scrolled_rect(panel_rect),
                self.visible_sections(),
                &self.snapshot,
                point,
            ) {
                return Some(action);
            }
        }
        if self.compositing_picker.open {
            match self.compositing_picker_hit_logical(panel_rect, point) {
                SelectHit::Row(index) => {
                    if let Some(target) = self.compositing_picker_target {
                        return crate::widgets::property_panel_compositing::action_for_row(
                            target, index,
                        );
                    }
                }
                SelectHit::Inside => return None,
                SelectHit::Outside => {}
            }
        }
        // Image Search / Generate popovers — overlay controls win
        // over everything beneath them (they extend out of the rail).
        if self.image_panel.search_open || self.image_panel.generate_open {
            if let Some(action) =
                crate::widgets::property_panel_image_assets::image_popover_action_at(
                    self.scrolled_rect(panel_rect),
                    self.visible_sections(),
                    &self.image_panel,
                    self.image_gen_profile.as_ref(),
                    point,
                )
            {
                return Some(action);
            }
        }
        // Font-family picker rows (searchable overlay).
        if self.font_picker.open {
            let entries = self.font_picker_entries();
            if let Some(action) = crate::widgets::property_panel_typography::font_picker_action_at(
                self.scrolled_rect(panel_rect),
                self.visible_sections(),
                &entries,
                self.font_import_supported,
                &self.font_picker,
                point,
            ) {
                return Some(action);
            }
        }
        if self.fill_type_picker.open {
            match self.fill_type_picker_hit_logical(panel_rect, point) {
                SelectHit::Row(idx) => {
                    if let Some(fill_type) = crate::widgets::property_panel_fill::fill_type_at(idx)
                    {
                        return Some(PropertyPanelAction::SetFillType {
                            index: self.fill_type_picker_index,
                            fill_type,
                        });
                    }
                }
                SelectHit::Inside => return None,
                SelectHit::Outside => {}
            }
        }
        // Effects "+" add-menu: when open, its rows win over the panel
        // body; clicks inside its chrome are swallowed.
        if self.effect_add_picker_open {
            match self.effect_add_menu_hit_logical(panel_rect, point) {
                EffectAddMenuHit::Row(action) => return Some(action),
                EffectAddMenuHit::Inside => return None,
                EffectAddMenuHit::Outside => {}
            }
        }
        if self.interaction_menu_open {
            match self.interaction_menu_hit_logical(panel_rect, point) {
                InteractionMenuHit::Row(action) => return Some(action),
                InteractionMenuHit::Inside => return None,
                InteractionMenuHit::Outside => {}
            }
        }
        // The open fill `⋯` menu and Auto layout alignment popover
        // overlay the sections below them: their rows win and their
        // chrome swallows the press. One walk serves both checks and the
        // section hit-test below.
        let popups_open = self.fill_menu_open.is_some() || self.layout_align_popover_open;
        let walked = (popups_open && self.point_in_design_popup_clip(panel_rect, point))
            .then(|| self.popup_action_rects(panel_rect));
        if let Some(rects) = walked.as_deref() {
            let row_at = |is_row: fn(&PropertyPanelAction) -> bool| {
                rects
                    .iter()
                    .find(|(action, rect)| is_row(action) && rect.contains(point))
                    .map(|(action, _)| action.clone())
            };
            if self.fill_menu_contains_in(rects, panel_rect, point) {
                return row_at(crate::widgets::property_panel_fill_menu::is_fill_menu_row);
            }
            if let Some(action) =
                row_at(crate::widgets::property_panel_flex::is_layout_align_popover_row)
            {
                return Some(action);
            }
            if self.layout_align_popover_contains_in(rects, panel_rect, point) {
                return None;
            }
        }
        if !self.point_in_section_viewport(panel_rect, point) {
            return None;
        }
        let scrolled = self.scrolled_rect(panel_rect);
        let component_block_y =
            scrolled.origin.y + crate::widgets::property_panel_inputs::panel_header_height();
        let visible = self.visible_sections();
        if let Some(index) = crate::widgets::property_panel_instance::option_index_at(
            scrolled.origin.x,
            crate::widgets::property_panel_variants::buttons_y(&visible, component_block_y),
            scrolled.size.x,
            self.visible_sections().component_button,
            point,
        ) {
            if let Some(option) = self.instance_component_options.get(index) {
                return Some(PropertyPanelAction::SetInstanceComponent(option.id.clone()));
            }
        }
        let rects = walked.unwrap_or_else(|| self.popup_action_rects(panel_rect));
        // Picker rows live in `rects` AFTER the dropdown rect, so
        // a row hit takes priority — `rev()` makes the picker rows
        // tested first and short-circuits before the dropdown
        // toggle, otherwise clicking a row would just re-toggle.
        for (action, rect) in rects.into_iter().rev() {
            if (rect).contains(point) {
                if let PropertyPanelAction::DragShaderUniform { target, index, .. } = &action {
                    // A press jumps the slider to the pointer.
                    if let Some(jumped) = self.shader_slider_action(*target, *index, rect, point.x)
                    {
                        return Some(jumped);
                    }
                }
                if let PropertyPanelAction::SetCornerSmoothing(_) = &action {
                    return Some(PropertyPanelAction::SetCornerSmoothing(
                        crate::widgets::property_panel_corner_smoothing::slider_value(
                            rect, point.x,
                        ),
                    ));
                }
                if let PropertyPanelAction::AdjustEffectParam { effect, field, .. } = &action {
                    return Some(PropertyPanelAction::AdjustEffectParam {
                        effect: *effect,
                        field: *field,
                        new_value: crate::widgets::property_panel_effects::slider_value(
                            rect, point.x,
                        ),
                    });
                }
                return Some(action);
            }
        }
        None
    }

    /// Row index of the open Export select popup under `point`, or
    /// `None` when no popup is open / the cursor is off every row.
    /// The index counts only the option rows (`SetExportScale` /
    /// `SetExportFormat`), matching `paint_select_popup`'s row walk,
    /// so it can drive the popup's hover highlight.
    pub fn export_picker_row_at(&self, panel_rect: Rect, point: Point2D) -> Option<usize> {
        let _density = self.density_scope();
        self.export_picker_row_at_logical(panel_rect, point)
    }

    fn export_picker_row_at_logical(&self, panel_rect: Rect, point: Point2D) -> Option<usize> {
        let _density = self.density_scope();
        if !self.export_scale_picker_open && !self.export_format_picker_open {
            return None;
        }
        if !self.point_in_section_viewport(panel_rect, point) {
            return None;
        }
        sections::action_button_rects_with_fill_picker(
            self.scrolled_rect(panel_rect),
            self.visible_sections(),
            &self.snapshot.effects,
            &self.snapshot.fills,
            &self.snapshot.interactions,
            self.fill_type_picker.open,
            self.fill_type_picker_index,
            self.font_picker.open,
            self.font_weight_picker_open,
            self.export_scale_picker_open,
            self.export_format_picker_open,
            self.layout_align_popover_open,
        )
        .into_iter()
        .filter(|(a, _)| {
            matches!(
                a,
                PropertyPanelAction::SetExportScale(_) | PropertyPanelAction::SetExportFormat(_)
            )
        })
        .position(|(_, rect)| (rect).contains(point))
    }

    pub fn image_adjustment_drag_action(
        &self,
        panel_rect: Rect,
        field: de_editor_core::ImageAdjustmentField,
        x: f32,
    ) -> Option<PropertyPanelAction> {
        let _density = self.density_scope();
        let point = Point2D::new(x, panel_rect.origin.y);
        if self.is_multi || !self.image_fill_popover_open {
            return None;
        }
        sections::image_fill_popover_adjustment_action_for_drag(
            self.scrolled_rect(panel_rect),
            self.visible_sections(),
            &self.snapshot,
            field,
            point.x,
        )
    }

    /// The corner smoothing value under `x` while its slider is being
    /// dragged (#389); `None` when the row is not on show.
    pub fn corner_smoothing_drag_action(
        &self,
        panel_rect: Rect,
        x: f32,
    ) -> Option<PropertyPanelAction> {
        let _density = self.density_scope();
        if self.is_multi {
            return None;
        }
        sections::action_button_rects_with_fill_picker(
            self.scrolled_rect(panel_rect),
            self.visible_sections(),
            &self.snapshot.effects,
            &self.snapshot.fills,
            &self.snapshot.interactions,
            self.fill_type_picker.open,
            self.fill_type_picker_index,
            self.font_picker.open,
            self.font_weight_picker_open,
            self.export_scale_picker_open,
            self.export_format_picker_open,
            self.layout_align_popover_open,
        )
        .into_iter()
        .find_map(|(action, rect)| match action {
            PropertyPanelAction::SetCornerSmoothing(_) => {
                Some(PropertyPanelAction::SetCornerSmoothing(
                    crate::widgets::property_panel_corner_smoothing::slider_value(rect, x),
                ))
            }
            _ => None,
        })
    }

    pub fn effect_radius_drag_action(
        &self,
        panel_rect: Rect,
        effect_index: usize,
        x: f32,
    ) -> Option<PropertyPanelAction> {
        let _density = self.density_scope();
        let point = Point2D::new(x, panel_rect.origin.y);
        if self.is_multi {
            return None;
        }
        sections::action_button_rects_with_fill_picker(
            self.scrolled_rect(panel_rect),
            self.visible_sections(),
            &self.snapshot.effects,
            &self.snapshot.fills,
            &self.snapshot.interactions,
            self.fill_type_picker.open,
            self.fill_type_picker_index,
            self.font_picker.open,
            self.font_weight_picker_open,
            self.export_scale_picker_open,
            self.export_format_picker_open,
            self.layout_align_popover_open,
        )
        .into_iter()
        .find_map(|(action, rect)| match action {
            PropertyPanelAction::AdjustEffectParam { effect, field, .. }
                if effect == effect_index =>
            {
                Some(PropertyPanelAction::AdjustEffectParam {
                    effect,
                    field,
                    new_value: crate::widgets::property_panel_effects::slider_value(rect, point.x),
                })
            }
            _ => None,
        })
    }

    /// The slider value under `x` for row `index` of shader paint
    /// `target`, while that slider is being dragged (#164).
    pub fn shader_uniform_drag_action(
        &self,
        panel_rect: Rect,
        target: de_editor_core::ShaderTarget,
        index: usize,
        x: f32,
    ) -> Option<PropertyPanelAction> {
        let _density = self.density_scope();
        if self.is_multi {
            return None;
        }
        self.popup_action_rects(panel_rect)
            .into_iter()
            .find_map(|(action, rect)| match action {
                PropertyPanelAction::DragShaderUniform {
                    target: t,
                    index: i,
                    ..
                } if t == target && i == index => self.shader_slider_action(target, index, rect, x),
                _ => None,
            })
    }

    fn shader_slider_action(
        &self,
        target: de_editor_core::ShaderTarget,
        index: usize,
        slider: Rect,
        x: f32,
    ) -> Option<PropertyPanelAction> {
        let _density = self.density_scope();
        let body = crate::widgets::property_panel_shader_body::body_for(&self.snapshot, target)?;
        crate::widgets::property_panel_shader_body::drag_value(target, index, body, slider, x)
    }

    pub fn image_fill_popover_contains(&self, panel_rect: Rect, point: Point2D) -> bool {
        let _density = self.density_scope();
        self.image_fill_popover_contains_logical(panel_rect, point)
    }

    fn image_fill_popover_contains_logical(&self, panel_rect: Rect, point: Point2D) -> bool {
        let _density = self.density_scope();
        !self.is_multi
            && self.image_fill_popover_open
            && sections::image_fill_popover_contains(
                self.scrolled_rect(panel_rect),
                self.visible_sections(),
                &self.snapshot,
                point,
            )
    }

    /// Focusable Tile-scale input inside the floating image-fill
    /// editor. Hosts call this before the rail's regular input walker
    /// because the popover can extend left over the canvas.
    pub fn image_fill_popover_input_at(
        &self,
        panel_rect: Rect,
        point: Point2D,
    ) -> Option<PropertyFocus> {
        let _density = self.density_scope();
        if self.is_multi || !self.image_fill_popover_open {
            return None;
        }
        sections::image_fill_popover_input_at(
            self.scrolled_rect(panel_rect),
            self.visible_sections(),
            &self.snapshot,
            point,
        )
    }

    // Font-picker / image-popover overlay accessors (entries,
    // contains, hover index, max scroll) live in
    // `property_panel_overlay_hit.rs` — same `impl PropertyPanel`,
    // split for the 800-line cap.

    /// Hit-test the panel at `point` and return which input row
    /// (if any) contains the click. The layout walk mirrors the
    /// per-kind section filtering applied in `paint`, so rects
    /// after a skipped section don't drift out of alignment.
    pub fn hit_test(&self, panel_rect: Rect, point: Point2D) -> Option<PropertyFocus> {
        let _density = self.density_scope();
        if self.is_multi {
            // Inputs inert in v1 multi-select aggregate view.
            return None;
        }
        if matches!(self.tab, de_editor_core::PropertyTab::Code) {
            // The Code tab paints no Design input rows — a click must
            // not focus an invisible input (paint + hit-test agree).
            return None;
        }
        if self.page_only {
            return self.page_input_at(panel_rect, point);
        }
        if !self.point_in_section_viewport(panel_rect, point) {
            return None;
        }
        let motion = self.motion_input_rects(panel_rect);
        for (focus, rect) in sections::editable_input_rects(
            self.scrolled_rect(panel_rect),
            self.visible_sections(),
            &self.snapshot.fills,
            &self.snapshot.effects,
        )
        .into_iter()
        .chain(motion)
        {
            if (rect).contains(point) {
                return Some(focus);
            }
        }
        None
    }

    /// The Motion section's From / To / Duration / Delay input rects
    /// (#154), scrolled like every other input.
    pub fn motion_input_rects(&self, panel_rect: Rect) -> Vec<(PropertyFocus, Rect)> {
        let _density = self.density_scope();
        crate::widgets::property_panel_motion::motion_input_rects_in_panel(
            self.scrolled_rect(panel_rect),
            self.visible_sections(),
            &self.snapshot.effects,
            &self.snapshot.fills,
            &self.snapshot.interactions,
        )
    }

    /// Index into `action_button_rects_with_fill_picker` of the action
    /// button under `point`, or `None`. Design-tab single-select only —
    /// drives the per-button `theme.button_hover` wash. Shares the
    /// walker geometry with `hit_test_action` + paint so it can't drift.
    pub fn action_hover_index(&self, panel_rect: Rect, point: Point2D) -> Option<usize> {
        let _density = self.density_scope();
        self.action_hover_index_logical(panel_rect, point)
    }

    fn action_hover_index_logical(&self, panel_rect: Rect, point: Point2D) -> Option<usize> {
        let _density = self.density_scope();
        if self.is_multi || matches!(self.tab, de_editor_core::PropertyTab::Code) {
            return None;
        }
        if self.page_only {
            return None;
        }
        if self.fill_type_picker.open
            && !matches!(
                self.fill_type_picker_hit_logical(panel_rect, point),
                SelectHit::Outside
            )
        {
            return None;
        }
        if self.compositing_picker_contains_logical(panel_rect, point) {
            return None;
        }
        if !self.point_in_section_viewport(panel_rect, point) {
            return None;
        }
        sections::action_button_rects_with_fill_picker(
            self.scrolled_rect(panel_rect),
            self.visible_sections(),
            &self.snapshot.effects,
            &self.snapshot.fills,
            &self.snapshot.interactions,
            self.fill_type_picker.open,
            self.fill_type_picker_index,
            self.font_picker.open,
            self.font_weight_picker_open,
            self.export_scale_picker_open,
            self.export_format_picker_open,
            self.layout_align_popover_open,
        )
        .iter()
        .position(|(_, r)| (*r).contains(point))
    }

    /// The button a press on `action` lights up while held. The Code
    /// view's own buttons track presses on the codegen state; everything
    /// else in the panel, Design-view Code chips included, is a panel
    /// action addressed by its index.
    pub fn pressed_target(
        &self,
        action: &PropertyPanelAction,
        panel_rect: Rect,
        point: Point2D,
    ) -> Option<de_editor_core::ButtonPressTarget> {
        let _density = self.density_scope();
        match action {
            PropertyPanelAction::Codegen(codegen_action)
                if !matches!(
                    codegen_action,
                    crate::widgets::property_panel_action::CodegenAction::OpenInCodeView(_)
                ) =>
            {
                crate::widgets::property_panel_code::codegen_hover_for_action(*codegen_action)
                    .map(de_editor_core::ButtonPressTarget::Codegen)
            }
            _ => self
                .action_hover_index(panel_rect, point)
                .map(de_editor_core::ButtonPressTarget::PropertyPanel),
        }
    }

    /// Whether `point` is on the Code view's header close button.
    pub fn close_hover_at(&self, panel_rect: Rect, point: Point2D) -> bool {
        let _density = self.density_scope();
        crate::widgets::property_panel_header::header_hit(self.tab, panel_rect, point).is_some()
    }
}
