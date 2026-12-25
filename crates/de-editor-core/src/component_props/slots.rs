//! Component slots (#376): properties of type `slot`, each bound to a frame
//! inside the master.
//!
//! A slot is stored as any other property, `{"type":"slot","bind":[{"node":
//! <frame>,"field":"children"}]}`; the frame's own children are its default
//! content and the frame's `slot` list names the preferred components. An
//! instance's content is the `children` of its `descendants[<frame>]` entry,
//! so rendering, export and detach need nothing new.
//!
//! An outer master can expose a nested instance's slot like any property
//! (`props.<name>`); its content then lands on the `nested/<frame>` key.
//!
//! This module resolves names to that key and answers what may go in; the
//! writes are in `slots_write.rs`.

use std::borrow::Cow;
use std::collections::HashSet;

use jian_ops_schema::component_props::{BindingField, ComponentProperty, ComponentPropertyType};
use jian_ops_schema::node::{FrameNode, PenNode, RefNode};
use serde_json::{Map, Value};

use super::check::{find_in_subtree, properties_of, PropsContext};
use super::PropsError;
use crate::component_backing::find_node_in_document;
use crate::instance_anchor::locate_path;
use crate::instance_descendants::{is_replacement, owns_children, PATH_SEPARATOR};
use crate::pen_node_ext::PenNodeExt;
use crate::NodeId;

/// The property type of a slot. The schema keeps types it does not name
/// verbatim, so files need no new field.
pub const SLOT_TYPE: &str = "slot";
/// The binding field of a slot.
pub const SLOT_FIELD: &str = "children";
/// Most `props.<name>` hops a slot is followed through nested instances.
const MAX_EXPOSURES: usize = 16;

/// The property type of a slot, as a schema value.
pub fn slot_type() -> ComponentPropertyType {
    ComponentPropertyType::Other(SLOT_TYPE.into())
}

/// The field a slot binds, as a schema value.
pub fn slot_field() -> BindingField {
    BindingField::Other(SLOT_FIELD.into())
}

/// Whether `kind` is the slot type.
pub fn is_slot(kind: &ComponentPropertyType) -> bool {
    kind.as_str() == SLOT_TYPE
}

/// Whether `field` is the one a slot binds.
pub fn is_slot_field(field: &BindingField) -> bool {
    matches!(field, BindingField::Other(name) if name == SLOT_FIELD)
}

/// One slot of a master, followed to its frame.
#[derive(Debug, Clone)]
pub struct SlotTarget<'a> {
    pub name: String,
    /// The `descendants` key of the frame, relative to the instance.
    pub key: String,
    /// The frame in the master that declares it.
    pub frame: &'a FrameNode,
    /// What shows while an instance sets nothing: the frame's children, or
    /// what a nested instance of the master puts in their place.
    pub default: Cow<'a, [PenNode]>,
    /// Component (or component set) ids offered first.
    pub preferred: Vec<String>,
}

impl SlotTarget<'_> {
    /// The content shown while an instance sets none.
    pub fn default_content(&self) -> &[PenNode] {
        &self.default
    }
}

/// `content, actions`: the slots an error offers.
fn describe_slots(master: &PenNode) -> String {
    let names: Vec<&str> = properties_of(master)
        .into_iter()
        .flatten()
        .filter(|(_, property)| is_slot(&property.kind))
        .map(|(name, _)| name.as_str())
        .collect();
    if names.is_empty() {
        "none (the component declares no slots)".into()
    } else {
        names.join(", ")
    }
}

impl<'a> PropsContext<'a> {
    /// The slot `name` of the component `master_id`.
    pub fn slot(&self, master_id: &str, name: &str) -> Result<SlotTarget<'a>, PropsError> {
        self.slot_in(self.master(master_id)?, name, 0)
    }

    /// Every slot of `master` that reaches its frame, in name order.
    pub fn slots(&self, master: &'a PenNode) -> Vec<SlotTarget<'a>> {
        properties_of(master)
            .into_iter()
            .flatten()
            .filter(|(_, property)| is_slot(&property.kind))
            .filter_map(|(name, _)| self.slot_in(master, name, 0).ok())
            .collect()
    }

    fn slot_in(
        &self,
        master: &'a PenNode,
        name: &str,
        hops: usize,
    ) -> Result<SlotTarget<'a>, PropsError> {
        let property = properties_of(master)
            .and_then(|properties| properties.get(name))
            .filter(|property| is_slot(&property.kind))
            .ok_or_else(|| PropsError::UnknownSlot {
                component: master.id_str().to_string(),
                name: name.to_string(),
                allowed: describe_slots(master),
            })?;
        self.follow(master, name, property, hops)
            .ok_or_else(|| PropsError::SlotUnbound(name.to_string()))
    }

    fn follow(
        &self,
        master: &'a PenNode,
        name: &str,
        property: &ComponentProperty,
        hops: usize,
    ) -> Option<SlotTarget<'a>> {
        let binding = property.bind.first()?;
        // The master's own root is the instance, not a place inside it.
        if binding.node == master.id_str() {
            return None;
        }
        match (find_in_subtree(master, &binding.node)?, &binding.field) {
            (PenNode::Frame(frame), field) if is_slot_field(field) => Some(SlotTarget {
                name: name.to_string(),
                key: binding.node.clone(),
                frame,
                default: Cow::Borrowed(frame.children.as_deref().unwrap_or_default()),
                preferred: frame
                    .slot
                    .clone()
                    .or_else(|| property.preferred.clone())
                    .unwrap_or_default(),
            }),
            (PenNode::Ref(nested), BindingField::Prop(inner)) if hops < MAX_EXPOSURES => {
                let inner = self
                    .slot_in(self.master(&nested.target).ok()?, inner, hops + 1)
                    .ok()?;
                Some(SlotTarget {
                    name: name.to_string(),
                    default: own_content(nested, &inner.key).unwrap_or(inner.default),
                    key: format!("{}{PATH_SEPARATOR}{}", binding.node, inner.key),
                    frame: inner.frame,
                    preferred: property.preferred.clone().unwrap_or(inner.preferred),
                })
            }
            _ => None,
        }
    }

    /// The slot `path` names on `instance`: a slot name, or
    /// `nestedId/slotName` for an instance inside it (its master's, or one
    /// in the content of another slot). The key is relative to `instance`.
    pub fn instance_slot(
        &self,
        instance: &PenNode,
        path: &str,
    ) -> Result<SlotTarget<'a>, PropsError> {
        let PenNode::Ref(reference) = instance else {
            return Err(PropsError::InstanceNotFound(instance.id_str().to_string()));
        };
        let Some((prefix, name)) = path.rsplit_once(PATH_SEPARATOR) else {
            return self.slot(&reference.target, path);
        };
        let nested = locate_path(self.doc, instance, prefix)
            .and_then(|hit| hit.component)
            .ok_or_else(|| {
                PropsError::InstanceNotFound(format!(
                    "{}{PATH_SEPARATOR}{prefix}",
                    reference.base.id
                ))
            })?;
        let mut slot = self.slot(&nested, name)?;
        slot.key = format!("{prefix}{PATH_SEPARATOR}{}", slot.key);
        Ok(slot)
    }

    /// Refuse content that shows a component inside itself: the renderer
    /// would drop it. `key` is where in `instance` the content goes.
    pub fn check_slot_content(
        &self,
        instance: &PenNode,
        key: &str,
        nodes: &[PenNode],
    ) -> Result<(), PropsError> {
        self.check_content_around(instance, key, nodes, || {
            self.components_around(instance.id_str())
        })
    }

    /// [`Self::check_slot_content`] for an instance whose surrounding
    /// components (`around`) the caller knows.
    pub(super) fn check_content_around(
        &self,
        instance: &PenNode,
        key: &str,
        nodes: &[PenNode],
        around: impl FnOnce() -> Vec<String>,
    ) -> Result<(), PropsError> {
        let mut targets = Vec::new();
        collect_targets(nodes, &mut targets);
        if targets.is_empty() {
            return Ok(());
        }
        let mut outer = around();
        if let PenNode::Ref(reference) = instance {
            outer.push(reference.target.clone());
        }
        outer.extend(self.nested_components(instance, key));
        match targets
            .into_iter()
            .find(|target| self.shows_any(target, &outer))
        {
            Some(component) => Err(PropsError::SlotCycle {
                component,
                instance: instance.id_str().to_string(),
            }),
            None => Ok(()),
        }
    }

    /// Whether the component `from` is one of `wanted` or shows one:
    /// through its nested instances, or in the content those own.
    pub(crate) fn shows_any(&self, from: &str, wanted: &[String]) -> bool {
        self.visit_shown(vec![from.to_string()], &mut |shown| wanted.contains(shown))
            .is_none()
    }

    /// Every component `nodes` show, however deep.
    pub(super) fn shown_by(&self, nodes: &[PenNode]) -> HashSet<String> {
        let mut open = Vec::new();
        collect_targets(nodes, &mut open);
        self.visit_shown(open, &mut |_| false).unwrap_or_default()
    }

    /// Follow the components in `open` through what their masters show.
    /// `None` as soon as `stop` says so, else all of them.
    fn visit_shown(
        &self,
        mut open: Vec<String>,
        stop: &mut dyn FnMut(&String) -> bool,
    ) -> Option<HashSet<String>> {
        let mut seen = HashSet::new();
        while let Some(component) = open.pop() {
            if stop(&component) {
                return None;
            }
            if !seen.insert(component.clone()) {
                continue;
            }
            // A legacy `ref` may name a node that is no registered master.
            let root = self
                .components
                .resolved_root(self.doc, &NodeId::new(component.as_str()))
                .or_else(|| find_node_in_document(self.doc, &component));
            if let Some(root) = root {
                collect_targets(std::slice::from_ref(root), &mut open);
            }
        }
        Some(seen)
    }

    /// Whether the frame at `key` is part of what `instance` renders: an
    /// override may have replaced a node around it or swapped the nested
    /// instance it lies in. `key` is one a slot of the instance resolved to.
    pub(super) fn shows_key(&self, instance: &PenNode, key: &str) -> bool {
        let PenNode::Ref(reference) = instance else {
            return false;
        };
        let hides = |(path, entry): (&String, &Value)| {
            path != key && (is_replacement(entry) || owns_children(entry))
        };
        let overrides = reference.descendants.iter().flatten();
        if !key.contains(PATH_SEPARATOR) && !overrides.into_iter().any(hides) {
            return true;
        }
        let folded = self.with_folded_props(instance);
        locate_path(self.doc, folded.as_ref().unwrap_or(instance), key).is_some()
    }

    /// The instance with its `props` as the overrides they stand for;
    /// `None` when it sets none.
    fn with_folded_props(&self, instance: &PenNode) -> Option<PenNode> {
        let PenNode::Ref(reference) = instance else {
            return None;
        };
        reference.props.as_ref().filter(|props| !props.is_empty())?;
        let master = serde_json::to_value(self.master(&reference.target).ok()?).ok()?;
        let Value::Object(mut map) = serde_json::to_value(instance).ok()? else {
            return None;
        };
        super::fold_props_into_descendants(master.as_object()?, &mut map);
        serde_json::from_value(Value::Object(map)).ok()
    }

    /// The components whose content holds `key` of `instance`: the ones
    /// around the instance on its page, its own, and the nested instances
    /// on the way.
    pub(super) fn enclosing_components(&self, instance: &PenNode, key: &str) -> Vec<String> {
        let mut out = self.components_around(instance.id_str());
        if let PenNode::Ref(reference) = instance {
            out.push(reference.target.clone());
        }
        out.extend(self.nested_components(instance, key));
        out
    }

    /// The components of the nested instances on the way to `key`.
    pub(super) fn nested_components(&self, instance: &PenNode, key: &str) -> Vec<String> {
        key.match_indices(PATH_SEPARATOR)
            .filter_map(|(at, _)| locate_path(self.doc, instance, &key[..at])?.component)
            .collect()
    }

    /// The masters (and instances' components) that hold node `id`, itself
    /// left out.
    pub(super) fn components_around(&self, id: &str) -> Vec<String> {
        let pages = self.doc.pages.iter().flatten().map(|page| &page.children);
        let path = pages
            .chain([&self.doc.children])
            .find_map(|roots| crate::instance_view::ancestor_path(roots, id))
            .unwrap_or_default();
        path.iter()
            .filter(|node| node.id_str() != id)
            .filter_map(|node| match node {
                PenNode::Ref(reference) => Some(reference.target.clone()),
                other if self.is_master(other) => Some(other.id_str().to_string()),
                _ => None,
            })
            .collect()
    }

    /// Whether `node` of the document is a component master, without the
    /// search [`Self::is_component`] makes for an id that is none.
    pub(crate) fn is_master(&self, node: &PenNode) -> bool {
        matches!(node, PenNode::Frame(frame) if frame.reusable == Some(true))
            || self
                .components
                .find_by_id(&crate::NodeId::new(node.id_str()))
                .is_some()
    }

    /// Whether `component` is one of `preferred`, by its own id or by the
    /// component set it is a variant of.
    pub fn is_preferred(&self, preferred: &[String], component: &str) -> bool {
        preferred.iter().any(|id| id == component)
            || crate::component_set::set_containing(self.doc, component)
                .is_some_and(|set| preferred.iter().any(|id| id == set.id_str()))
    }

    /// Whether `id` may be listed as preferred: a component or a set.
    pub(super) fn is_component_or_set(&self, id: &str) -> bool {
        self.is_component(id)
            || find_node_in_document(self.doc, id)
                .is_some_and(|node| crate::component_set::component_set_of(node).is_some())
    }
}

/// The content the instance `nested` of a master sets at `key`.
fn own_content(nested: &RefNode, key: &str) -> Option<Cow<'static, [PenNode]>> {
    let children = nested.descendants.as_ref()?.get(key)?.get("children")?;
    serde_json::from_value::<Vec<PenNode>>(children.clone())
        .ok()
        .map(Cow::Owned)
}

/// The components `nodes` show, the content their instances own included.
pub(super) fn collect_targets(nodes: &[PenNode], out: &mut Vec<String>) {
    for node in nodes {
        if let PenNode::Ref(reference) = node {
            out.push(reference.target.clone());
            crate::instance_ids::for_each_owned_node(
                reference.descendants.iter().flatten(),
                &mut |owned, _| out.extend(owned_target(owned).map(str::to_string)),
            );
        }
        if let Some(children) = node.children() {
            collect_targets(children, out);
        }
    }
}

/// The component a node stored as JSON shows, when it is an instance.
pub(super) fn owned_target(node: &Map<String, Value>) -> Option<&str> {
    (node.get("type").and_then(Value::as_str) == Some("ref"))
        .then(|| node.get("ref").and_then(Value::as_str))
        .flatten()
}

/// Every slot fill the document holds for the frame `key` of the master
/// `master_id`: directly on its instances, and on the `nested/<key>` paths
/// of instances around them.
pub(super) fn count_fills(doc: &jian_ops_schema::PenDocument, master_id: &str, key: &str) -> usize {
    let nested_key = format!("{PATH_SEPARATOR}{key}");
    let filled = |entry: &Value| {
        crate::instance_descendants::is_replacement(entry)
            || crate::instance_descendants::owns_children(entry)
    };
    let hits = |target: Option<&str>, path: &str, entry: &Value| {
        ((path == key && target == Some(master_id)) || path.ends_with(&nested_key)) && filled(entry)
    };
    let mut count = 0;
    super::edit::for_each_node(doc, &mut |node| {
        let PenNode::Ref(reference) = node else {
            return;
        };
        let descendants = || reference.descendants.iter().flatten();
        count += descendants()
            .filter(|(path, entry)| hits(Some(&reference.target), path, entry))
            .count();
        crate::instance_ids::for_each_owned_node(descendants(), &mut |owned, _| {
            let nested = owned.get("descendants").and_then(Value::as_object);
            count += nested
                .into_iter()
                .flatten()
                .filter(|(path, entry)| hits(owned_target(owned), path, entry))
                .count();
        });
    });
    count
}
