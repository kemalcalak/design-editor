//! Dropping an instance on a slot on the canvas (#376): the slot frames an
//! instance shows, and the move of the dropped node into one.

use jian_ops_schema::node::PenNode;
use serde_json::Value;

use super::slots_write::{SlotEdit, SlotWrite};
use crate::drag_mutators::{auto_layout_direction, FlexDirection};
use crate::instance_anchor::locate_path;
use crate::instance_descendants::PATH_SEPARATOR;
use crate::pen_node_ext::PenNodeExt;
use crate::{walkers, EditorState, NodeId};

/// One slot frame of an instance as the canvas shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotDropFrame {
    pub slot: String,
    /// The frame's canvas id.
    pub anchor: NodeId,
    /// How the frame lays its content out; `None` when it is free-form.
    pub direction: Option<FlexDirection>,
    /// The canvas ids of the content the instance set, in order. Empty
    /// while it shows the default, which the first drop replaces.
    pub content: Vec<NodeId>,
}

/// A slot drop, positions relative to the slot frame.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotDrop {
    pub instance_id: NodeId,
    pub slot: String,
    /// Where among the slot's content the node goes.
    pub index: usize,
    pub x: f64,
    pub y: f64,
}

impl EditorState {
    /// The slots of `instance` that `dropped` may go into: `dropped` is an
    /// instance itself, and its component does not hold the slot.
    pub fn slot_drop_frames(&self, instance: &PenNode, dropped: &PenNode) -> Vec<SlotDropFrame> {
        let (PenNode::Ref(reference), PenNode::Ref(_)) = (instance, dropped) else {
            return Vec::new();
        };
        let context = self.props_context();
        let Ok(master) = context.master(&reference.target) else {
            return Vec::new();
        };
        if !self.is_subtree_unlocked(&NodeId::new(instance.id_str())) {
            return Vec::new();
        }
        context
            .slots(master)
            .into_iter()
            .filter(|slot| {
                context
                    .check_slot_content(instance, &slot.key, std::slice::from_ref(dropped))
                    .is_ok()
            })
            .filter_map(|slot| {
                let frame = locate_path(&self.doc, instance, &slot.key)?;
                let prefix = slot
                    .key
                    .rsplit_once(PATH_SEPARATOR)
                    .map_or(String::new(), |(prefix, _)| {
                        format!("{prefix}{PATH_SEPARATOR}")
                    });
                let own = reference
                    .descendants
                    .as_ref()
                    .and_then(|descendants| descendants.get(&slot.key))
                    .and_then(|entry| entry.get("children"))
                    .and_then(Value::as_array);
                let content = own
                    .into_iter()
                    .flatten()
                    .filter_map(|node| node.get("id")?.as_str())
                    .filter_map(|id| {
                        locate_path(&self.doc, instance, &format!("{prefix}{id}"))
                            .map(|hit| hit.anchor)
                    })
                    .collect();
                Some(SlotDropFrame {
                    slot: slot.name,
                    anchor: frame.anchor,
                    direction: auto_layout_direction(&frame.display),
                    content,
                })
            })
            .collect()
    }

    /// Move node `id` out of the page tree into a slot, keeping its id. A
    /// drop the slot refuses leaves the node where it was. The gesture that
    /// drags the node owns the undo step.
    pub(crate) fn move_node_to_slot(&mut self, id: &NodeId, drop: &SlotDrop) -> bool {
        let Some((parent, index)) = walkers::find_parent_and_index(self.active_children(), id)
        else {
            return false;
        };
        let Some(node) = walkers::extract_node(self.active_children_mut(), id) else {
            return false;
        };
        // Planned with the node out of the tree: its id is free for the slot.
        match self.plan_slot_drop(&node, drop) {
            Some((filled, anchor)) => {
                let written = super::edit::find_node_mut(&mut self.doc, drop.instance_id.as_str())
                    .map(|instance| *instance = filled)
                    .is_some();
                // The node stays selected under its new canvas id.
                let selected = std::iter::once(&mut self.selection.anchor);
                for entry in selected.chain(self.selection.set.iter_mut()) {
                    if entry == id {
                        *entry = anchor.clone();
                    }
                }
                written
            }
            None => {
                walkers::insert_into_parent(
                    self.active_children_mut(),
                    parent.as_ref(),
                    Some(index),
                    node,
                );
                false
            }
        }
    }

    /// The instance with `node` in the slot, and the node's canvas id there.
    fn plan_slot_drop(&self, node: &PenNode, drop: &SlotDrop) -> Option<(PenNode, NodeId)> {
        let context = self.props_context();
        let instance = context.instance_node(drop.instance_id.as_str()).ok()?;
        let slot = context.instance_slot(instance, &drop.slot).ok()?;
        let frame = locate_path(&self.doc, instance, &slot.key)?;
        let flows = auto_layout_direction(&frame.display).is_some();
        let mut node = node.clone();
        let base = node.base_mut();
        base.x = (!flows).then_some(drop.x);
        base.y = (!flows).then_some(drop.y);
        let path = match slot.key.rsplit_once(PATH_SEPARATOR) {
            Some((prefix, _)) => format!("{prefix}{PATH_SEPARATOR}{}", node.id_str()),
            None => node.id_str().to_string(),
        };
        let write = SlotWrite {
            node_id: drop.instance_id.as_str().to_string(),
            slot: drop.slot.clone(),
            edit: SlotEdit::Insert {
                nodes: vec![node],
                index: Some(drop.index),
            },
        };
        let filled = write.plan(context).ok()?;
        let anchor = locate_path(&self.doc, &filled, &path)?.anchor;
        Some((filled, anchor))
    }
}
