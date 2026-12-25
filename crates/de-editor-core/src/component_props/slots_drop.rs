//! Dropping an instance on a slot on the canvas (#376): the slot frames an
//! instance shows, and the move of the dropped node into one.

use std::collections::HashSet;

use jian_ops_schema::node::PenNode;
use serde_json::Value;

use super::check::properties_of;
use super::slots::is_slot;
use super::slots_write::{SlotEdit, SlotWrite};
use super::PropsError;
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
    /// The components of the nested instances the frame lies in.
    pub components: Vec<String>,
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
    /// Whether the component `id` has slots.
    pub fn component_has_slots(&self, id: &str) -> bool {
        let master = self.props_context().master(id);
        master
            .ok()
            .and_then(properties_of)
            .is_some_and(|all| all.values().any(|property| is_slot(&property.kind)))
    }

    /// The components that come along when the instance `node` is dropped:
    /// no slot in one of them may take it. `None` for any other node, which
    /// no slot takes by a drop.
    pub fn components_dropped_with(&self, node: &PenNode) -> Option<HashSet<String>> {
        matches!(node, PenNode::Ref(_))
            .then(|| self.props_context().shown_by(std::slice::from_ref(node)))
    }

    /// The slots `instance` shows. Only instances of the page tree have
    /// them, not one that is itself slot content.
    pub fn slot_drop_frames(&self, instance: &PenNode) -> Vec<SlotDropFrame> {
        let PenNode::Ref(reference) = instance else {
            return Vec::new();
        };
        let context = self.props_context();
        let Ok(master) = context.master(&reference.target) else {
            return Vec::new();
        };
        if !crate::mutators::subtree_unlocked(instance) {
            return Vec::new();
        }
        context
            .slots(master)
            .into_iter()
            .filter(|slot| context.shows_key(instance, &slot.key))
            .filter_map(|slot| {
                let frame = locate_path(&self.doc, instance, &slot.key)?;
                let own = reference
                    .descendants
                    .as_ref()
                    .and_then(|descendants| descendants.get(&slot.key))
                    .and_then(|entry| entry.get("children"))
                    .and_then(Value::as_array);
                // Content stands beside the frame in the same instance, so
                // its canvas id differs in the last part only.
                let frame_id = slot.key.rsplit(PATH_SEPARATOR).next()?;
                let scope = frame.anchor.as_str().strip_suffix(frame_id);
                let content = own
                    .into_iter()
                    .flatten()
                    .filter_map(|node| node.get("id")?.as_str())
                    .filter_map(|id| NodeId::new_opt(format!("{}{id}", scope?)))
                    .collect();
                Some(SlotDropFrame {
                    slot: slot.name,
                    anchor: frame.anchor,
                    direction: auto_layout_direction(&frame.display),
                    content,
                    components: context.nested_components(instance, &slot.key),
                })
            })
            .collect()
    }

    /// Move node `id` out of the page tree into a slot, keeping its id. A
    /// drop the slot refuses leaves the node where it was. The gesture that
    /// drags the node owns the undo step.
    pub(crate) fn move_node_to_slot(&mut self, id: &NodeId, drop: &SlotDrop) -> bool {
        self.moving_uses(id, |state| state.put_in_slot(id, drop))
    }

    fn put_in_slot(&mut self, id: &NodeId, drop: &SlotDrop) -> bool {
        let Some((parent, index)) = walkers::find_parent_and_index(self.active_children(), id)
        else {
            return false;
        };
        let Some(node) = walkers::extract_node(self.active_children_mut(), id) else {
            return false;
        };
        // Planned with the node out of the tree: its id is free for the slot.
        match self.plan_slot_drop(&node, drop) {
            Ok((filled, anchor)) => {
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
            Err(refused) => {
                if let PropsError::TooDeep { refusal, .. } = refused {
                    self.refuse_nesting(refusal);
                }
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
    fn plan_slot_drop(
        &self,
        node: &PenNode,
        drop: &SlotDrop,
    ) -> Result<(PenNode, NodeId), PropsError> {
        let context = self.props_context();
        let instance = context.instance_node(drop.instance_id.as_str())?;
        let slot = context.instance_slot(instance, &drop.slot)?;
        let hidden = || PropsError::SlotHidden {
            name: slot.name.clone(),
            instance: drop.instance_id.as_str().to_string(),
        };
        let frame = locate_path(&self.doc, instance, &slot.key).ok_or_else(hidden)?;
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
        let filled = write.plan(context)?;
        let shown = locate_path(&self.doc, &filled, &path).ok_or_else(hidden)?;
        Ok((filled, shown.anchor))
    }
}
