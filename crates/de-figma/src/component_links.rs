//! Figma component properties and variants, kept as `componentProperties`,
//! `props` and `componentSet` instead of being flattened away (#419).
//!
//! Conversion runs as before and expands every instance into a frame. While
//! it does, [`ComponentLinks`] remembers which Figma layer each converted
//! node came from. Afterwards [`link_pages`] turns an expanded instance back
//! into a `ref` when its component declares properties (or is a variant), by
//! writing down every difference from the master as `props` and
//! `descendants`. The expanded frame is the reference: the `ref` has to
//! resolve to exactly that frame, and an instance that cannot stays the frame
//! it was, with a warning.
//!
//! - [`source`]: the properties, bindings and variant sets the file declares;
//! - [`link`]: the pass over the converted pages;
//! - [`master`]: what a converted master declares;
//! - [`diff`]: one expanded instance against its master;
//! - [`report`]: the warnings.

mod diff;
mod link;
mod master;
mod report;
mod source;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_fallback;
#[cfg(test)]
mod tests_hidden;
#[cfg(test)]
mod tests_random;
#[cfg(test)]
mod tests_stored;
#[cfg(test)]
mod tests_values;

pub(crate) use link::link_pages;

use crate::common::ConversionContext;
use crate::converters::convert_node;
use crate::figma_types::FigGuid;
use crate::kiwi::FigValue;
use crate::tree::TreeNode;
use de_editor_core::PenNodeExt;
use jian_ops_schema::constraints::Constraints;
use jian_ops_schema::node::{PenNode, PenNodeBase};
use report::{Report, Row};
use source::{Assigned, Component, SetSource};
use std::collections::{HashMap, HashSet};

/// The key `instance::apply` stores a nested instance's property values
/// under. The importer's own passes read the Figma key as a component swap,
/// so the values travel under a private one.
pub(crate) const ASSIGNED_KEY: &str = "__assignedProperties";

/// Marks a layer inside an instance that the instance overrides.
pub(crate) const OVERRIDDEN_KEY: &str = "__overridden";

/// Whether instances of components with properties are linked back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LinkMode {
    Linked,
    /// Leave every instance expanded; the baseline the tests compare with.
    #[cfg(test)]
    Flat,
}

/// An instance that was expanded into a frame.
struct InstanceSource {
    component: usize,
    /// The property values the instance sets, by canonical definition.
    assigned: Vec<(FigGuid, Assigned)>,
}

/// What conversion has to remember to link instances back.
pub(crate) struct ComponentLinks {
    /// Every component on the imported pages.
    components: Vec<Component>,
    by_guid: HashMap<FigGuid, usize>,
    by_id: HashMap<String, usize>,
    /// Components whose master is in the converted document.
    found: HashSet<usize>,
    sets: HashMap<FigGuid, SetSource>,
    /// Definition → the definition it stands for.
    aliases: HashMap<FigGuid, FigGuid>,
    /// Nested instances whose component a property picks.
    swap_layers: HashSet<FigGuid>,
    /// Layers whose visibility a property drives.
    toggled_layers: HashSet<FigGuid>,
    /// Layers in the flow of an auto-layout parent.
    in_flow: HashSet<FigGuid>,
    /// The Figma layer of node `fig_<index>`.
    origins: Vec<Option<FigGuid>>,
    instances: HashMap<usize, InstanceSource>,
    /// Hidden layers kept so a property can show them.
    kept_hidden: HashSet<usize>,
    /// Whether the component being converted can be linked, innermost last.
    owners: Vec<bool>,
    /// How many of `owners` are instances being expanded.
    expanding: usize,
    report: Report,
}

/// The number in a `fig_<n>` id.
fn node_index(id: &str) -> Option<usize> {
    id.strip_prefix("fig_")?.parse().ok()
}

/// Give a hidden layer an absolute place. The layout engine gives a hidden
/// child of an auto layout its space, and the loader's repair grows a parent
/// around one in any layout; neither happens in Figma. Shown again, the layer
/// is where it would be without the constraints as long as its parent is no
/// auto layout.
fn leave_flow(base: &mut PenNodeBase) {
    if base.constraints.is_none() {
        base.constraints = Some(Constraints::default());
    }
    base.x.get_or_insert(0.0);
    base.y.get_or_insert(0.0);
}

/// A hidden layer is only imported when a boolean component property can show
/// it, and then as a hidden node (#419). One in the flow of an auto layout is
/// not: nothing could show it in its place without a gap while it is hidden.
pub(crate) fn convert_hidden_child(
    parent: &TreeNode,
    child: &TreeNode,
    parent_stack_mode: Option<&str>,
    ctx: &mut ConversionContext<'_>,
) -> Option<PenNode> {
    let links = ctx.links.as_ref()?;
    // In an instance only a changed one says more than the master's does.
    if !links.keeps_hidden(&parent.figma, &child.figma)
        || (links.is_expanding() && !is_overridden(child))
    {
        return None;
    }
    // The master reports what its hidden layers lose; its instances repeat it.
    let is_repeat = links.is_expanding();
    let warnings = ctx.warnings.len();
    let node = convert_node(child, parent_stack_mode, ctx);
    if is_repeat {
        ctx.warnings.truncate(warnings);
    }
    let mut node = node?;
    ctx.links.as_mut()?.hide(&mut node);
    Some(node)
}

fn is_overridden(node: &TreeNode) -> bool {
    node.figma.get(OVERRIDDEN_KEY).is_some() || node.children.iter().any(is_overridden)
}

/// Start converting the content of `component`, for one of its instances or
/// for the master itself.
pub(crate) fn enter_component(
    ctx: &mut ConversionContext<'_>,
    component: &FigValue,
    instance: bool,
) {
    if let Some(links) = &mut ctx.links {
        links.enter(component, instance);
    }
}

/// Finish the content started by the matching [`enter_component`].
pub(crate) fn leave_component(ctx: &mut ConversionContext<'_>, instance: bool) {
    if let Some(links) = &mut ctx.links {
        links.leave(instance);
    }
}

impl ComponentLinks {
    /// Read the components of the imported pages. `None` when no component
    /// has properties or variants: conversion then does nothing extra.
    pub(crate) fn prepare(
        pages: &[&TreeNode],
        component_map: &HashMap<String, String>,
    ) -> Option<Self> {
        source::read(pages, component_map)
    }

    fn enter(&mut self, component: &FigValue, instance: bool) {
        let linkable = component
            .get("guid")
            .and_then(FigGuid::from_value)
            .and_then(|guid| self.by_guid.get(&guid))
            .is_some_and(|index| self.components[*index].is_linkable());
        self.owners.push(linkable);
        self.expanding += usize::from(instance);
    }

    fn leave(&mut self, instance: bool) {
        self.owners.pop();
        self.expanding = self.expanding.saturating_sub(usize::from(instance));
    }

    /// Whether the content converted now belongs to an instance.
    fn is_expanding(&self) -> bool {
        self.expanding > 0
    }

    /// Whether a hidden layer stays in the document because a boolean
    /// property of its component shows it.
    fn keeps_hidden(&self, parent: &FigValue, child: &FigValue) -> bool {
        self.owners.last() == Some(&true)
            && parent.get_str("type") != Some("BOOLEAN_OPERATION")
            && crate::mask::figma_mask_type(child).is_none()
            && child
                .get("guid")
                .and_then(FigGuid::from_value)
                .is_some_and(|guid| {
                    self.toggled_layers.contains(&guid) && !self.in_flow.contains(&guid)
                })
    }

    /// Mark a converted layer as kept but hidden.
    fn hide(&mut self, node: &mut PenNode) {
        if let Some(index) = node_index(node.id_str()) {
            self.kept_hidden.insert(index);
        }
        let base = node.base_mut();
        base.visible = Some(false);
        leave_flow(base);
    }

    /// Whether the auto layout of its parent places a converted layer.
    fn is_in_flow(&self, node: &PenNode) -> bool {
        self.origin(node)
            .is_some_and(|guid| self.in_flow.contains(&guid))
    }

    /// Remember the layer a node was converted from.
    pub(crate) fn record(&mut self, node: &PenNode, figma: &FigValue) {
        let Some(index) = node_index(node.id_str()) else {
            return;
        };
        if self.origins.len() <= index {
            self.origins.resize(index + 1, None);
        }
        self.origins[index] = figma.get("guid").and_then(FigGuid::from_value);
    }

    /// Remember that `node` is an instance of `component`.
    pub(crate) fn record_instance(
        &mut self,
        node: &PenNode,
        figma: &FigValue,
        component: &FigValue,
    ) {
        let assigned = source::assigned_values(figma, &self.aliases);
        let target = component
            .get("guid")
            .and_then(FigGuid::from_value)
            .and_then(|guid| self.by_guid.get(&guid));
        match (target, node_index(node.id_str())) {
            (Some(component), Some(index)) => {
                self.instances.insert(
                    index,
                    InstanceSource {
                        component: *component,
                        assigned,
                    },
                );
            }
            _ if assigned.is_empty() => {}
            _ => self.report.add(Row::ComponentNotImported {
                component: component.get_str("name").unwrap_or("").to_string(),
            }),
        }
    }

    fn origin(&self, node: &PenNode) -> Option<FigGuid> {
        self.origins
            .get(node_index(node.id_str())?)
            .copied()
            .flatten()
    }

    fn instance(&self, node: &PenNode) -> Option<&InstanceSource> {
        self.instances.get(&node_index(node.id_str())?)
    }

    fn is_kept_hidden(&self, node: &PenNode) -> bool {
        node_index(node.id_str()).is_some_and(|index| self.kept_hidden.contains(&index))
    }
}
