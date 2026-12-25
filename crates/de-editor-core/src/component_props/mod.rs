//! Component properties (#367): named text / boolean / instance / colour
//! inputs a master declares (`componentProperties`) and its instances set
//! by name (`props`).
//!
//! An instance's `props` become `descendants` patches right before it
//! expands ([`fold_props_into_descendants`], called by the render resolver,
//! the inspector's display merge and detach), so canvas, export, codegen
//! and preview share the one override path. An explicit `descendants`
//! entry for the same field wins.
//!
//! A property of type `slot` (#376, `slots.rs`) is bound to a frame of the
//! master; an instance fills it by name, stored as that frame's
//! `descendants[..].children`.
//!
//! Writes ([`ComponentPropertyCommand`]) are planned against the document
//! first, so MCP refuses a bad call with the same message the apply would
//! give: unknown names list the allowed `name (type)` pairs.

mod check;
mod edit;
mod error;
mod panel;
mod resolve;
mod slots;
mod slots_drop;
mod slots_lint;
mod slots_panel;
mod slots_write;
mod summary;

pub use check::{describe, find_in_subtree, properties_of, PropsContext};
pub use edit::{ComponentPropertyCommand, PlannedUpsert, PropertyUpsert};
pub use error::PropsError;
pub use panel::{PanelPropRow, PanelProperties};
pub use slots::{is_slot, slot_field, slot_type, SlotTarget, SLOT_FIELD, SLOT_TYPE};
pub use slots_drop::{SlotDrop, SlotDropFrame};
pub use slots_lint::{non_preferred_content, NonPreferredContent};
pub use slots_panel::PanelSlotRow;
pub use slots_write::{PlannedSlot, SlotEdit, SlotWrite};
pub use summary::{
    instances_setting, property_names, property_summaries, slot_summaries, PropertySummary,
};

pub(crate) use resolve::fold_props_into_descendants;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_edit;
#[cfg(test)]
mod tests_panel;
#[cfg(test)]
mod tests_slots;
#[cfg(test)]
mod tests_slots_nesting;
#[cfg(test)]
mod tests_slots_panel;
#[cfg(test)]
mod tests_slots_shown;
