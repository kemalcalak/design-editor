//! The property panel's slot rows (#376): what an instance shows in each
//! slot of its master, the components it may add, and the two writes.

use jian_ops_schema::node::PenNode;
use serde_json::Value;

use super::check::PropsContext;
use super::slots::SlotTarget;
use super::slots_write::{SlotEdit, SlotWrite};
use super::ComponentPropertyCommand;
use crate::component_instances::{build_instance_node, InstanceSpec};
use crate::id_allocator::SequentialIdAllocator;
use crate::pen_node_ext::PenNodeExt;
use crate::{EditorState, NodeId};

/// One slot of the selected instance.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PanelSlotRow {
    pub name: String,
    /// The instance shows content of its own.
    pub filled: bool,
    /// The names of the nodes in it.
    pub content: Vec<String>,
    /// The slot names preferred components; without any, every component
    /// is offered.
    pub has_preferred: bool,
    /// The components the add button offers, as `(id, name)`. Ones that
    /// would end up inside themselves are left out.
    pub choices: Vec<(String, String)>,
}

impl EditorState {
    fn selected_slots(&self) -> Option<(&PenNode, Vec<SlotTarget<'_>>)> {
        if self.selection_count() != 1 {
            return None;
        }
        let instance @ PenNode::Ref(reference) = self.selected_node()? else {
            return None;
        };
        let context = self.props_context();
        let slots = context.slots(context.master(&reference.target).ok()?);
        (!slots.is_empty()).then_some((instance, slots))
    }

    /// The slot rows for the current single selection: one per slot of the
    /// selected instance's component.
    pub fn panel_slots(&self) -> Vec<PanelSlotRow> {
        let Some((instance, slots)) = self.selected_slots() else {
            return Vec::new();
        };
        let PenNode::Ref(reference) = instance else {
            return Vec::new();
        };
        let context = self.props_context();
        slots
            .iter()
            .map(|slot| {
                let own = reference
                    .descendants
                    .as_ref()
                    .and_then(|descendants| descendants.get(&slot.key))
                    .and_then(|entry| entry.get("children"))
                    .and_then(Value::as_array);
                PanelSlotRow {
                    name: slot.name.clone(),
                    filled: own.is_some(),
                    content: match own {
                        Some(nodes) => nodes.iter().map(|node| self.owned_name(node)).collect(),
                        None => slot
                            .default_content()
                            .iter()
                            .map(|node| self.content_name(node))
                            .collect(),
                    },
                    has_preferred: !slot.preferred.is_empty(),
                    choices: self.slot_choices(context, instance, slot),
                }
            })
            .collect()
    }

    fn content_name(&self, node: &PenNode) -> String {
        let shown = match node {
            PenNode::Ref(reference) => self.component_name(&reference.target),
            _ => None,
        };
        node.base()
            .name
            .clone()
            .or(shown)
            .unwrap_or_else(|| node.type_tag().to_string())
    }

    fn owned_name(&self, node: &Value) -> String {
        let text = |key: &str| node.get(key).and_then(Value::as_str);
        text("name")
            .map(str::to_string)
            .or_else(|| self.component_name(text("ref")?))
            .or_else(|| text("type").map(str::to_string))
            .unwrap_or_default()
    }

    fn component_name(&self, id: &str) -> Option<String> {
        self.components
            .find_by_id(&NodeId::new(id))
            .map(|component| component.name.clone())
    }

    fn slot_choices(
        &self,
        context: PropsContext<'_>,
        instance: &PenNode,
        slot: &SlotTarget<'_>,
    ) -> Vec<(String, String)> {
        let named: Vec<(String, String)> = if slot.preferred.is_empty() {
            self.components
                .sorted_options()
                .iter()
                .map(|option| (option.id.clone(), option.name.clone()))
                .collect()
        } else {
            slot.preferred
                .iter()
                .filter(|id| context.is_component_or_set(id))
                .map(|id| {
                    let name = self.component_name(id).or_else(|| {
                        crate::component_backing::find_node_in_document(&self.doc, id)?
                            .base()
                            .name
                            .clone()
                    });
                    (id.clone(), name.unwrap_or_else(|| id.clone()))
                })
                .collect()
        };
        let outer = context.enclosing_components(instance, &slot.key);
        named
            .into_iter()
            .filter(|(id, _)| !context.shows_any(id, &outer))
            .collect()
    }

    /// Add an instance of choice `choice` to slot `index` of the selected
    /// instance, as one undo step. The selection stays, so the next one can
    /// follow.
    pub fn add_to_selected_slot(&mut self, index: usize, choice: usize) -> bool {
        let rows = self.panel_slots();
        let Some((row, (component, _))) = rows
            .get(index)
            .and_then(|row| Some((row, row.choices.get(choice)?)))
        else {
            return false;
        };
        let Some(node) = self.new_slot_instance(component) else {
            return false;
        };
        self.write_selected_slot(
            row.name.clone(),
            SlotEdit::Insert {
                nodes: vec![node],
                index: None,
            },
        )
    }

    /// Show the master's content in slot `index` of the selected instance
    /// again.
    pub fn reset_selected_slot(&mut self, index: usize) -> bool {
        let rows = self.panel_slots();
        let Some(row) = rows.get(index).filter(|row| row.filled) else {
            return false;
        };
        self.write_selected_slot(row.name.clone(), SlotEdit::Reset)
    }

    fn write_selected_slot(&mut self, slot: String, edit: SlotEdit) -> bool {
        let command = ComponentPropertyCommand::Slot(SlotWrite {
            node_id: self.selection.anchor.as_str().to_string(),
            slot,
            edit,
        });
        self.apply_component_property(&command).is_ok()
    }

    /// A fresh instance of `component`; a set gives its default variant.
    fn new_slot_instance(&self, component: &str) -> Option<PenNode> {
        let variant =
            crate::component_set::resolve_target(&self.doc, component, Some(&Default::default()))
                .ok()
                .flatten();
        let target = variant
            .as_ref()
            .map_or(component, |target| target.master_id.as_str());
        let shown = variant
            .as_ref()
            .map_or(component, |target| target.set_id.as_str());
        let spec = InstanceSpec {
            target,
            x: None,
            y: None,
            name: crate::component_backing::find_node_in_document(&self.doc, shown)
                .and_then(|node| node.base().name.clone()),
            descendants: Default::default(),
        };
        let mut allocator = SequentialIdAllocator::for_document(&self.doc, 1).ok()?;
        let mut node = build_instance_node(spec, &mut allocator, &mut Default::default())
            .ok()
            .flatten()?;
        if let (PenNode::Ref(reference), Some(target)) = (&mut node, variant) {
            reference.variant = Some(target.values);
        }
        Some(node)
    }
}
