//! The Component, Properties and Slots sections (#402), at the top of the
//! panel for an instance, a component, a component set and the nodes inside
//! them. Each shows only while it has rows.
//!
//! This is where their rows start and how tall they are; the rows
//! themselves live in `property_panel_instance`, `_variants`,
//! `_component_props` and `_slots`.

use crate::widgets::property_panel_component_props::prop_row_step;
use crate::widgets::property_panel_inputs::{
    section_bottom, section_gap, section_header_height, ROW_GAP,
};
use crate::widgets::property_panel_instance as instance;
use crate::widgets::property_panel_visibility::VisibleSections;

/// Where a section's first row starts, from its top.
pub(crate) fn rows_top(section_top: f32) -> f32 {
    section_top + section_header_height()
}

/// Where the variant rows start: below the section's own buttons.
pub(crate) fn variants_top(visible: &VisibleSections, component_top: f32) -> f32 {
    let lead = instance::row_count(visible.component_button);
    rows_top(component_top) + lead as f32 * prop_row_step()
}

/// A section around `content` px of rows; no rows, no section.
fn around(content: f32) -> f32 {
    if content <= 0.0 {
        return 0.0;
    }
    section_header_height() + content + section_bottom() + section_gap()
}

fn around_rows(rows: usize) -> f32 {
    around(rows as f32 * prop_row_step() - ROW_GAP)
}

pub(crate) fn component_height(visible: &VisibleSections) -> f32 {
    if !visible.create_component {
        return 0.0;
    }
    around_rows(instance::row_count(visible.component_button) + visible.variant_rows.rows())
}

pub(crate) fn properties_height(visible: &VisibleSections) -> f32 {
    if !visible.create_component {
        return 0.0;
    }
    around_rows(visible.component_props.rows())
}

pub(crate) fn slots_height(visible: &VisibleSections) -> f32 {
    if !visible.create_component {
        return 0.0;
    }
    around(visible.slot_rows.height())
}
