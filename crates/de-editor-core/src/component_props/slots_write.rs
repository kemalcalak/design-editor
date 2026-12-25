//! Slot writes (#376): fill, add to and reset an instance's slot, and
//! declare a slot on a master. Each is planned against the document first,
//! so a refused write changes nothing and names its reason.

use std::collections::HashSet;

use jian_ops_schema::component_props::{ComponentProperty, PropertyBinding};
use jian_ops_schema::node::PenNode;
use jian_ops_schema::PenDocument;
use serde_json::{Map, Value};

use super::check::PropsContext;
use super::edit::{find_node_mut, PlannedUpsert, PropertyUpsert};
use super::slots::{count_fills, is_slot, is_slot_field, slot_type};
use super::PropsError;
use crate::id_allocator::IdAllocator;
use crate::instance_anchor::{locate_path, DescendantTarget};
use crate::instance_descendants::{
    self as desc, find_owned_node_mut, is_replacement, PATH_SEPARATOR,
};
use crate::nesting_depth::{KeptUses, NestingCheck};
use crate::pen_node_ext::PenNodeExt;
use crate::NodeId;

/// What a [`SlotWrite`] does.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotEdit {
    /// Show exactly these nodes; none leaves the slot empty.
    Fill(Vec<PenNode>),
    /// Add nodes at `index` (the end when `None`). The first ones replace
    /// the master's default content.
    Insert {
        nodes: Vec<PenNode>,
        index: Option<usize>,
    },
    /// Show the master's default content again.
    Reset,
}

/// One slot of one instance to write. The nodes keep their ids: the caller
/// mints ids no other node uses.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotWrite {
    pub node_id: String,
    /// A slot name, or `nestedId/slotName`.
    pub slot: String,
    pub edit: SlotEdit,
}

impl SlotWrite {
    /// The nodes the write brings.
    pub fn nodes(&self) -> &[PenNode] {
        match &self.edit {
            SlotEdit::Fill(nodes) | SlotEdit::Insert { nodes, .. } => nodes,
            SlotEdit::Reset => &[],
        }
    }

    pub(crate) fn nodes_mut(&mut self) -> &mut [PenNode] {
        match &mut self.edit {
            SlotEdit::Fill(nodes) | SlotEdit::Insert { nodes, .. } => nodes,
            SlotEdit::Reset => &mut [],
        }
    }

    /// The ids the write brings, its content's own included.
    pub(super) fn claimed_ids(&self) -> Vec<String> {
        fn walk(nodes: &[PenNode], out: &mut Vec<String>) {
            for node in nodes {
                out.push(node.id_str().to_string());
                crate::instance_ids::for_each_owned_id(node, &mut |id| out.push(id.to_string()));
                walk(node.children().map_or(&[], Vec::as_slice), out);
            }
        }
        let mut out = Vec::new();
        walk(self.nodes(), &mut out);
        out
    }

    /// The instance as the write leaves it.
    pub fn plan(&self, context: PropsContext<'_>) -> Result<PenNode, PropsError> {
        self.plan_with(context, None, |claimed| {
            crate::walkers::document_uses_any_id(context.doc, claimed)
        })
    }

    /// [`Self::plan`] for a caller that knows which ids are in use, and in a
    /// run where instances stand.
    pub(super) fn plan_with(
        &self,
        context: PropsContext<'_>,
        uses: Option<&KeptUses>,
        in_use: impl FnOnce(&HashSet<&str>) -> bool,
    ) -> Result<PenNode, PropsError> {
        let instance = context.instance_node(&self.node_id)?;
        let slot = context.instance_slot(instance, &self.slot)?;
        let nesting = context.nesting(uses);
        let path = nesting.path_of(&NodeId::new(&self.node_id));
        let path = path.unwrap_or_default();
        let too_deep = |refusal| PropsError::TooDeep {
            name: slot.name.clone(),
            refusal,
        };
        // Before anything below recurses into the nodes.
        let height = crate::nesting_depth::forest_depth(self.nodes());
        crate::nesting_depth::check_node_depth(path.len() + height)
            .map_err(|refusal| too_deep(refusal.into()))?;
        self.check_ids(context.doc, in_use)?;
        let updated = context.fill_slot(instance, &self.slot, &self.edit, || {
            context.components_around(&self.node_id)
        })?;
        nesting.replacing(&path, &updated).map_err(too_deep)?;
        Ok(updated)
    }

    /// Every id the content brings must be new, and used once.
    fn check_ids(
        &self,
        doc: &PenDocument,
        in_use: impl FnOnce(&HashSet<&str>) -> bool,
    ) -> Result<(), PropsError> {
        let ids = self.claimed_ids();
        let mut claimed = HashSet::new();
        let twice = ids
            .iter()
            .find(|id| id.is_empty() || !claimed.insert(id.as_str()));
        if let Some(id) = twice {
            return Err(PropsError::SlotIdTaken(id.clone()));
        }
        if claimed.is_empty() || !in_use(&claimed) {
            return Ok(());
        }
        let taken = ids
            .iter()
            .find(|id| crate::walkers::document_uses_any_id(doc, &HashSet::from([id.as_str()])));
        match taken {
            Some(id) => Err(PropsError::SlotIdTaken(id.clone())),
            None => Ok(()),
        }
    }
}

impl<'a> PropsContext<'a> {
    fn nesting(&self, uses: Option<&'a KeptUses>) -> NestingCheck<'a> {
        NestingCheck {
            doc: self.doc,
            components: self.components,
            uses,
        }
    }

    /// `instance` with `edit` applied to its slot `path` (as
    /// [`Self::instance_slot`] takes it). The instance need not be in the
    /// document yet; `around` gives the components it stands in or will
    /// stand in. Ids and the nesting limit are the caller's to check.
    pub fn fill_slot(
        &self,
        instance: &PenNode,
        path: &str,
        edit: &SlotEdit,
        around: impl FnOnce() -> Vec<String>,
    ) -> Result<PenNode, PropsError> {
        let slot = self.instance_slot(instance, path)?;
        let invalid = |reason: String| PropsError::InvalidSlotContent {
            name: slot.name.clone(),
            reason,
        };
        let nodes = match edit {
            SlotEdit::Fill(nodes) | SlotEdit::Insert { nodes, .. } => nodes.as_slice(),
            SlotEdit::Reset => &[],
        };
        if !matches!(edit, SlotEdit::Reset) && !self.shows_key(instance, &slot.key) {
            return Err(PropsError::SlotHidden {
                name: slot.name.clone(),
                instance: instance.id_str().to_string(),
            });
        }
        self.check_content_around(instance, &slot.key, nodes, around)?;
        let values = nodes
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<Vec<Value>, _>>()
            .map_err(|error| invalid(error.to_string()))?;
        let Ok(Value::Object(mut map)) = serde_json::to_value(instance) else {
            return Err(PropsError::InstanceNotFound(instance.id_str().to_string()));
        };
        let owner = owner_of(self.doc, instance, &slot.key);
        let overrides = desc::descendants_mut(&mut map);
        let content = match edit {
            SlotEdit::Reset => None,
            SlotEdit::Fill(_) => Some(values),
            SlotEdit::Insert { index, .. } => {
                let mut content = content_at(overrides, owner.as_ref(), &slot.key)
                    .cloned()
                    .unwrap_or_default();
                let at = index.unwrap_or(content.len()).min(content.len());
                content.splice(at..at, values);
                Some(content)
            }
        };
        let replaces = !matches!(edit, SlotEdit::Insert { .. });
        write_content(overrides, owner.as_ref(), &slot.key, content, replaces);
        if overrides.is_empty() {
            map.remove("descendants");
        }
        serde_json::from_value(Value::Object(map)).map_err(|error| invalid(error.to_string()))
    }
}

/// An instance that itself sits in owned content: its own `descendants`
/// may already fill the slot (a filled instance dropped into another one).
struct Owner {
    entry_key: String,
    node_id: String,
    /// The slot's key inside that instance.
    key: String,
}

fn owner_of(doc: &PenDocument, instance: &PenNode, key: &str) -> Option<Owner> {
    key.match_indices(PATH_SEPARATOR).find_map(|(at, _)| {
        match locate_path(doc, instance, &key[..at])?.target {
            DescendantTarget::Owned { entry_key, node_id } => Some(Owner {
                entry_key,
                node_id,
                key: key[at + 1..].to_string(),
            }),
            DescendantTarget::Patch { .. } => None,
        }
    })
}

/// The `descendants` of the owned instance.
fn owner_overrides<'m>(
    overrides: &'m mut Map<String, Value>,
    owner: &Owner,
) -> Option<&'m mut Map<String, Value>> {
    let entry = overrides.get_mut(&owner.entry_key)?;
    find_owned_node_mut(entry, &owner.entry_key, &owner.node_id)?
        .get_mut("descendants")?
        .as_object_mut()
}

/// The content the instance sets for the slot, the outer entry first.
fn content_at<'m>(
    overrides: &'m mut Map<String, Value>,
    owner: Option<&Owner>,
    key: &str,
) -> Option<&'m Vec<Value>> {
    let outer = overrides.get(key).is_some_and(desc::owns_children);
    let entry = if outer {
        overrides.get(key)
    } else {
        let owner = owner?;
        owner_overrides(overrides, owner)?.get(&owner.key)
    };
    entry?.get("children")?.as_array()
}

/// Store `content` as the slot's children, or take the instance's own away
/// (`None`). `replaces`: the old content leaves, and with it the overrides
/// kept for the instances in it.
fn write_content(
    overrides: &mut Map<String, Value>,
    owner: Option<&Owner>,
    key: &str,
    content: Option<Vec<Value>>,
    replaces: bool,
) {
    let mut gone = HashSet::new();
    let refills = content.is_some();
    if let Some(owner) = owner {
        if let Some(own) = owner_overrides(overrides, owner) {
            take_content(own, &owner.key, refills, &mut gone);
        }
    }
    take_content(overrides, key, refills, &mut gone);
    if replaces {
        let prefix = key
            .rsplit_once(PATH_SEPARATOR)
            .map_or(String::new(), |(prefix, _)| {
                format!("{prefix}{PATH_SEPARATOR}")
            });
        overrides.retain(|path, _| {
            path.strip_prefix(&prefix)
                .is_none_or(|rest| !gone.contains(crate::instance_ids::first_segment(rest)))
        });
    }
    if let Some(content) = content {
        let entry = overrides
            .entry(key.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(entry) = entry {
            entry.insert("children".into(), Value::Array(content));
        }
    }
}

/// Remove the content stored at `key`, noting the ids it held. Other
/// overrides of the frame stay. A frame the instance replaced with a
/// container of its own stays while new content follows (`refills`), else
/// it goes, so the master's frame is back.
fn take_content(
    overrides: &mut Map<String, Value>,
    key: &str,
    refills: bool,
    gone: &mut HashSet<String>,
) {
    let Some(entry) = overrides.get_mut(key) else {
        return;
    };
    crate::instance_ids::for_each_owned_node([(&key.to_string(), &*entry)], &mut |node, _| {
        gone.extend(crate::instance_ids::json_node_id(node).map(str::to_string));
    });
    let keeps_node = !is_replacement(entry)
        || (refills
            && matches!(
                entry.get("type").and_then(Value::as_str),
                Some("frame" | "group" | "rectangle")
            ));
    if keeps_node {
        gone.remove(desc::replacement_root_id(entry, key));
    }
    let empty = match entry {
        Value::Object(entry) if keeps_node => {
            entry.remove("children");
            entry.is_empty()
        }
        _ => true,
    };
    if empty {
        overrides.remove(key);
    }
}

/// What declaring a slot writes besides the property itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlannedSlot {
    /// The frame in this master the slot binds; `None` when it exposes a
    /// nested instance's slot.
    pub frame: Option<String>,
    /// The frame's `slot` list.
    pub preferred: Option<Vec<String>>,
    /// Default content to write into the frame.
    pub default: Option<Vec<PenNode>>,
}

impl PropertyUpsert {
    /// Check a slot declaration (`self.kind` or the existing property is a
    /// slot) and build it.
    pub(super) fn plan_slot<'a>(
        &self,
        context: PropsContext<'a>,
        master: &'a PenNode,
        name: &str,
        existing: Option<&ComponentProperty>,
    ) -> Result<PlannedUpsert, PropsError> {
        let was_slot = existing.filter(|property| is_slot(&property.kind));
        let bind: Vec<PropertyBinding> = match (&self.bind, existing) {
            (Some(bind), _) => bind.clone(),
            (None, Some(existing)) => existing.bind.clone(),
            (None, None) => Vec::new(),
        };
        let [binding] = bind.as_slice() else {
            return Err(PropsError::SlotBinding {
                name: name.to_string(),
                reason: "it binds exactly one frame inside the component, \
                         {\"node\":<frame id>,\"field\":\"children\"}"
                    .into(),
            });
        };
        if self.bind.is_some() || was_slot.is_none() {
            context.check_binding(master, name, &slot_type(), &binding.node, &binding.field)?;
        }
        let shared = super::check::properties_of(master)
            .into_iter()
            .flatten()
            .find(|(other, property)| {
                is_slot(&property.kind)
                    && other.as_str() != self.rename_from.as_deref().unwrap_or(name)
                    && property.bind.first() == Some(binding)
            });
        if let Some((other, _)) = shared {
            return Err(PropsError::SlotBinding {
                name: name.to_string(),
                reason: format!("slot {other:?} already binds {}", binding.node),
            });
        }
        // Content is stored under the frame's id, so it cannot follow the
        // slot to another frame.
        if let Some(old) = was_slot.and_then(|property| property.bind.first()) {
            if old != binding {
                let source = self.rename_from.as_deref().unwrap_or(name);
                let instances = super::instances_setting(context.doc, master.id_str(), source);
                if instances > 0 {
                    return Err(PropsError::SlotInUse {
                        name: source.to_string(),
                        instances,
                    });
                }
            }
        }
        for id in self.preferred.iter().flatten() {
            if !context.is_component_or_set(id) {
                return Err(PropsError::UnknownComponent {
                    name: name.to_string(),
                    value: id.clone(),
                });
            }
        }
        let preferred = self
            .preferred
            .clone()
            .map(|list| (!list.is_empty()).then_some(list));
        let direct = is_slot_field(&binding.field);
        let default = self.default_nodes(context, master, name, binding)?;
        let old_frame = was_slot
            .and_then(|property| super::check::find_in_subtree(master, &property.bind[0].node));
        let kept = || match (
            old_frame,
            super::check::find_in_subtree(master, &binding.node),
        ) {
            // A slot that moves to another frame takes its list along.
            (Some(PenNode::Frame(old)), _) if old.slot.is_some() => old.slot.clone(),
            (_, Some(PenNode::Frame(frame))) => frame.slot.clone(),
            _ => None,
        };
        Ok(PlannedUpsert {
            property: ComponentProperty {
                kind: slot_type(),
                default: None,
                preferred: if direct {
                    None
                } else {
                    preferred
                        .clone()
                        .unwrap_or_else(|| existing.and_then(|p| p.preferred.clone()))
                },
                bind: bind.clone(),
            },
            write_default: None,
            slot: Some(PlannedSlot {
                frame: direct.then(|| binding.node.clone()),
                preferred: if direct {
                    preferred.unwrap_or_else(kept)
                } else {
                    None
                },
                default,
            }),
        })
    }

    /// The default content the call gives, checked.
    fn default_nodes(
        &self,
        context: PropsContext<'_>,
        master: &PenNode,
        name: &str,
        binding: &PropertyBinding,
    ) -> Result<Option<Vec<PenNode>>, PropsError> {
        let Some(default) = &self.default else {
            return Ok(None);
        };
        let invalid = |reason: String| PropsError::InvalidSlotContent {
            name: name.to_string(),
            reason,
        };
        if !is_slot_field(&binding.field) {
            return Err(invalid(
                "the nested component owns this slot's default; change it there".into(),
            ));
        }
        let nodes: Vec<PenNode> = serde_json::from_value(default.clone())
            .map_err(|error| invalid(format!("the default is an array of nodes: {error}")))?;
        let nesting = context.nesting(None);
        let path = nesting.path_of(&NodeId::new(&binding.node));
        let path = path.unwrap_or_default();
        let too_deep = |refusal| PropsError::TooDeep {
            name: name.to_string(),
            refusal,
        };
        // Before anything below recurses into the nodes.
        let height = crate::nesting_depth::forest_depth(&nodes);
        crate::nesting_depth::check_node_depth(path.len() + height)
            .map_err(|refusal| too_deep(refusal.into()))?;
        let mut targets = Vec::new();
        super::slots::collect_targets(&nodes, &mut targets);
        let mut outer = context.components_around(master.id_str());
        outer.push(master.id_str().to_string());
        if let Some(component) = targets
            .into_iter()
            .find(|target| context.shows_any(target, &outer))
        {
            return Err(PropsError::SlotCycle {
                component,
                instance: master.id_str().to_string(),
            });
        }
        nesting.as_children(&path, &nodes).map_err(too_deep)?;
        Ok(Some(nodes))
    }
}

/// Fresh ids for default content, the content of its instances included.
pub(super) fn mint_ids(doc: &PenDocument, nodes: &[PenNode]) -> Option<Vec<PenNode>> {
    let mut allocator = crate::id_allocator::SequentialIdAllocator::for_document(doc, 1).ok()?;
    mint_ids_with(nodes, &mut allocator, &mut HashSet::new())
}

pub(super) fn mint_ids_with(
    nodes: &[PenNode],
    allocator: &mut dyn IdAllocator,
    taken: &mut HashSet<NodeId>,
) -> Option<Vec<PenNode>> {
    nodes
        .iter()
        .map(|node| crate::walkers::deep_clone_with_allocator(node, allocator, taken).ok())
        .collect()
}

/// Write a declared slot's list and default content into its frame, and
/// take the list off the frame it was bound to before.
pub(super) fn apply_slot_declaration(
    doc: &mut PenDocument,
    old_frame: Option<&str>,
    planned: PlannedSlot,
) {
    if let Some(old) = old_frame.filter(|old| planned.frame.as_deref() != Some(*old)) {
        clear_preferred(doc, old);
    }
    let Some(PenNode::Frame(frame)) = planned
        .frame
        .as_deref()
        .and_then(|frame| find_node_mut(doc, frame))
    else {
        return;
    };
    frame.slot = planned.preferred;
    if let Some(default) = planned.default {
        frame.children = Some(default);
    }
}

/// Take the preferred list off `frame`, which is no slot any more.
pub(super) fn clear_preferred(doc: &mut PenDocument, frame: &str) {
    if let Some(PenNode::Frame(frame)) = find_node_mut(doc, frame) {
        frame.slot = None;
    }
}

/// The frame in the master that a slot property binds itself.
pub(super) fn bound_frame(property: &ComponentProperty) -> Option<String> {
    property
        .bind
        .first()
        .filter(|binding| is_slot(&property.kind) && is_slot_field(&binding.field))
        .map(|binding| binding.node.clone())
}

/// How many instances fill the slot `name` of `master_id`.
pub(super) fn fills_of(doc: &PenDocument, master_id: &str, name: &str) -> usize {
    let components = crate::ComponentLibrary::default();
    let context = PropsContext {
        doc,
        components: &components,
    };
    context
        .slot(master_id, name)
        .map_or(0, |slot| count_fills(doc, master_id, &slot.key))
}
