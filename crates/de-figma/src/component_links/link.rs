//! The pass over the converted pages: masters first (a component before the
//! ones that use it), then everything else.

use super::diff::instance_ref;
use super::master::{put_children, take_children, Master, Masters};
use super::report::{Flat, Report, Row};
use super::source::SetSource;
use super::{ComponentLinks, InstanceSource};
use crate::figma_types::FigGuid;
use de_editor_core::PenNodeExt;
use jian_ops_schema::component_set::{ComponentSet, VariantAxes, VariantValues};
use jian_ops_schema::node::PenNode;
use jian_ops_schema::page::PenPage;
use std::collections::HashMap;

struct Linker<'a> {
    links: &'a ComponentLinks,
    /// Masters not looked at yet: their frame and their children.
    pending: HashMap<usize, (PenNode, Vec<PenNode>)>,
    masters: Masters,
    report: Report,
}

/// Link the instances on converted pages to their masters and write what the
/// masters declare. Returns the warnings.
pub(crate) fn link_pages(pages: &mut [PenPage], mut links: ComponentLinks) -> Vec<String> {
    let report = std::mem::take(&mut links.report);
    let mut pending = HashMap::new();
    for page in pages.iter_mut() {
        take_masters(&mut page.children, &links, &mut pending);
    }
    links.found = pending.keys().copied().collect();
    let mut order: Vec<usize> = pending.keys().copied().collect();
    order.sort_unstable();
    let mut linker = Linker {
        links: &links,
        pending,
        masters: HashMap::new(),
        report,
    };
    for component in order {
        linker.finish_master(component);
    }
    for page in pages.iter_mut() {
        for node in &mut page.children {
            linker.link(node);
        }
    }
    let Linker {
        mut masters,
        report,
        ..
    } = linker;
    for page in pages.iter_mut() {
        restore(&mut page.children, &links, &mut masters);
    }
    report.into_warnings().collect()
}

fn component_of(node: &PenNode, links: &ComponentLinks) -> Option<usize> {
    match node {
        PenNode::Frame(frame) if frame.reusable == Some(true) => {
            links.component_by_id(&frame.base.id)
        }
        _ => None,
    }
}

/// Move the content of every master out of the pages.
fn take_masters(
    nodes: &mut [PenNode],
    links: &ComponentLinks,
    out: &mut HashMap<usize, (PenNode, Vec<PenNode>)>,
) {
    for node in nodes {
        match component_of(node, links) {
            Some(component) if !out.contains_key(&component) => {
                let children = take_children(node).unwrap_or_default();
                out.insert(component, (node.clone(), children));
            }
            Some(_) => {}
            // An expanded instance holds no master.
            None if links.instance(node).is_some() => {}
            None => {
                if let Some(children) = node.children_mut() {
                    take_masters(children, links, out);
                }
            }
        }
    }
}

/// Put the content back, with the properties and variants.
fn restore(nodes: &mut [PenNode], links: &ComponentLinks, masters: &mut Masters) {
    for node in nodes {
        if let Some(master) = component_of(node, links).and_then(|c| masters.remove(&c)) {
            let component = component_of(node, links).map(|c| &links.components[c]);
            if let PenNode::Frame(frame) = node {
                frame.component_properties = master.component_properties();
                frame.variant_values = component.and_then(|c| c.variant.clone());
            }
            put_children(node, Some(master.children));
            continue;
        }
        let set = links.origin(node).and_then(|guid| links.sets.get(&guid));
        if let (PenNode::Frame(frame), Some(set)) = (&mut *node, set) {
            frame.component_set = component_set(set, links);
        }
        if let Some(children) = node.children_mut() {
            restore(children, links, masters);
        }
    }
}

fn component_set(set: &SetSource, links: &ComponentLinks) -> Option<ComponentSet> {
    let variants: Vec<&VariantValues> = set
        .members
        .iter()
        .filter(|member| links.found.contains(member))
        .filter_map(|member| links.components[*member].variant.as_ref())
        .collect();
    let default = (*variants.first()?).clone();
    let mut axes = Vec::new();
    for axis in &set.axes {
        let used: Vec<&String> = variants.iter().filter_map(|v| v.get(axis)).collect();
        let ordered = set.orders.get(axis).into_iter().flatten();
        let mut values: Vec<String> = Vec::new();
        for value in ordered.chain(used.iter().copied()) {
            if used.contains(&value) && !values.contains(value) {
                values.push(value.clone());
            }
        }
        if !values.is_empty() {
            axes.push((axis.clone(), values));
        }
    }
    Some(ComponentSet {
        axes: VariantAxes(axes),
        default,
    })
}

impl Linker<'_> {
    /// Link the instances inside a master, after the masters they need. A
    /// master that is not pending is finished, missing, or being worked on
    /// (it contains itself).
    fn finish_master(&mut self, component: usize) {
        let Some((frame, mut children)) = self.pending.remove(&component) else {
            return;
        };
        for child in &mut children {
            self.link(child);
        }
        let master = Master::build(
            component,
            frame,
            children,
            self.links,
            &self.masters,
            &mut self.report,
        );
        self.masters.insert(component, master);
    }

    /// Link the instances in `node`, itself included. Returns the components
    /// the instances in it show.
    fn link(&mut self, node: &mut PenNode) -> Vec<usize> {
        let mut shown = Vec::new();
        if let Some(children) = node.children_mut() {
            for child in children {
                for component in self.link(child) {
                    if !shown.contains(&component) {
                        shown.push(component);
                    }
                }
            }
        }
        let links = self.links;
        let Some(source) = links.instance(node) else {
            return shown;
        };
        self.finish_master(source.component);
        let component = &links.components[source.component];
        if let PenNode::Ref(reference) = node {
            // A component without layers is a `ref` already.
            reference.variant = component.variant.clone();
            if !source.assigned.is_empty() {
                self.keep_flat(&component.name, Flat::NoLayers);
            }
            shown.push(source.component);
            return shown;
        }
        match self.reference(node, source, &shown) {
            Some(Ok(reference)) => {
                *node = reference;
                shown.push(source.component);
            }
            Some(Err(why)) => {
                self.keep_flat(&component.name, why);
                strip_hidden(node, links);
            }
            None => strip_hidden(node, links),
        }
        shown
    }

    /// The `ref` for an expanded instance, `None` when its component has
    /// nothing an instance could set.
    fn reference(
        &mut self,
        node: &mut PenNode,
        source: &InstanceSource,
        shown: &[usize],
    ) -> Option<Result<PenNode, Flat>> {
        let links = self.links;
        let component = &links.components[source.component];
        let Some(master) = self.masters.get(&source.component) else {
            return component.is_linkable().then_some(Err(Flat::NoMaster));
        };
        let is_swap = links
            .origin(node)
            .is_some_and(|guid| links.swap_layers.contains(&guid));
        if master.properties.is_empty() && component.variant.is_none() && !is_swap {
            return None;
        }
        // A component is not drawn inside an instance of itself.
        if shown.contains(&source.component) {
            return Some(Err(Flat::Recursive));
        }
        Some(instance_ref(
            node,
            source,
            links,
            &self.masters,
            &mut self.report,
        ))
    }

    fn keep_flat(&mut self, component: &str, why: Flat) {
        self.report.add(Row::InstanceKeptFlat {
            component: component.to_string(),
            why,
        });
    }
}

/// Drop the hidden layers that were kept for a property nothing can set now.
fn strip_hidden(node: &mut PenNode, links: &ComponentLinks) {
    let Some(mut children) = take_children(node) else {
        return;
    };
    children.retain(|child| !links.is_kept_hidden(child));
    for child in &mut children {
        strip_hidden(child, links);
    }
    put_children(node, Some(children));
}

impl ComponentLinks {
    /// The component whose master has the id `id`.
    pub(super) fn component_by_id(&self, id: &str) -> Option<usize> {
        self.by_id.get(id).copied()
    }

    /// Whether `id` is a master in the converted document.
    pub(super) fn is_master(&self, id: &str) -> bool {
        self.component_by_id(id)
            .is_some_and(|component| self.found.contains(&component))
    }

    /// The definition `def` stands for.
    pub(super) fn canonical(&self, def: FigGuid) -> FigGuid {
        crate::component_schema::canonical(&self.aliases, def)
    }
}
