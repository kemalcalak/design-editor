//! Painting of the Component, Properties and Slots sections, and what the
//! panel's icon-only buttons say on hover (#402).

use super::{PropertyPanel, PropertyPanelAction};
use crate::widgets::property_panel_component_sections as sections;
use crate::widgets::property_panel_inputs::{paint_section_end, paint_section_label};
use crate::widgets::property_panel_section_tops::SectionTops;
use crate::widgets::property_panel_sections::EditContext;
use crate::widgets::property_panel_slots::SlotAction;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};

impl PropertyPanel {
    /// Paint the three sections; `rect` is the unscrolled panel, whose edges
    /// bound the list of components worth painting. Returns Position's top.
    pub(super) fn paint_component_sections(
        &self,
        cx: &mut PaintCx<'_>,
        edit: &EditContext<'_>,
        tops: &SectionTops,
        rect: Rect,
    ) -> f32 {
        let visible = self.visible_sections();
        let (theme, labels) = (&self.theme, &self.labels);
        let (x, width) = (rect.origin.x, rect.size.x);
        for (title, top, height) in [
            (
                labels.component,
                tops.component,
                sections::component_height(&visible),
            ),
            (
                labels.properties,
                tops.properties,
                sections::properties_height(&visible),
            ),
            (labels.slots, tops.slots, sections::slots_height(&visible)),
        ] {
            if height > 0.0 {
                paint_section_label(cx, theme, title, x, top, width);
                paint_section_end(cx, theme, x, top, width, height);
            }
        }
        let bottom = tops.slots + sections::slots_height(&visible);
        if !visible.create_component {
            return bottom;
        }
        crate::widgets::property_panel_instance::paint(
            cx,
            theme,
            labels,
            visible.component_button,
            &self.instance_component_options,
            self.instance_component_target.as_deref(),
            self.component_name(),
            rect.origin.y,
            rect.origin.y + rect.size.y,
            x,
            sections::rows_top(tops.component),
            width,
        );
        crate::widgets::property_panel_variants::paint(
            cx,
            theme,
            labels,
            &self.variants,
            edit,
            x,
            sections::variants_top(&visible, tops.component),
            width,
        );
        crate::widgets::property_panel_component_props::paint(
            cx,
            theme,
            labels,
            &self.component_props,
            edit,
            x,
            sections::rows_top(tops.properties),
            width,
        );
        crate::widgets::property_panel_slots::paint(
            cx,
            theme,
            labels,
            &self.slots,
            x,
            sections::rows_top(tops.slots),
            width,
        );
        bottom
    }

    /// The name of the selected instance's component.
    pub(in crate::widgets) fn component_name(&self) -> &str {
        self.instance_component_name
            .as_deref()
            .unwrap_or(self.labels.missing_component)
    }

    /// The cut label under `point` ([`property_panel_cut_labels`]).
    ///
    /// [`property_panel_cut_labels`]: crate::widgets::property_panel_cut_labels
    pub fn cut_label_at(&self, panel_rect: Rect, point: Point2D) -> Option<usize> {
        let _density = self.density_scope();
        if self.page_only
            || matches!(self.tab, de_editor_core::PropertyTab::Code)
            || !self.point_in_section_viewport(panel_rect, point)
        {
            return None;
        }
        crate::widgets::property_panel_cut_labels::at(point)
    }

    /// What an icon-only button does, shown while the pointer rests on it.
    pub(super) fn action_tooltip(&self, action: &PropertyPanelAction) -> Option<&'static str> {
        use de_editor_core::interaction_edit::InteractionMenuTarget as T;
        use PropertyPanelAction as A;
        let labels = &self.labels;
        let slot_label = |slot: usize| {
            self.slots
                .get(slot)
                .map(|slot| crate::widgets::property_panel_slots::add_label(labels, slot))
        };
        match action {
            A::ToggleCornerExpand => Some(labels.corner_per_corner),
            A::SetStrokeStyle(de_editor_core::fills::StrokeStyleEdit::SwapEnds) => {
                Some(labels.stroke_swap_ends)
            }
            A::SetStrokeStyle(edit) => {
                crate::widgets::property_panel_stroke_style::cell_label(edit, labels)
            }
            A::GoToComponent => Some(labels.go_to_component),
            A::DetachInstance => Some(labels.detach_instance),
            A::ToggleInstanceComponentPicker => Some(labels.swap_component),
            A::Slot(SlotAction::Reset { .. }) => Some(labels.slot_reset),
            A::Slot(SlotAction::Add { slot, .. })
            | A::ToggleInteractionMenu(T::SlotContent { slot, .. }) => slot_label(*slot),
            A::ToggleNodeLock => Some(labels.lock),
            A::ToggleAppearanceMore | A::ToggleLayoutAlignPopover => Some(labels.more),
            _ => None,
        }
    }
}
