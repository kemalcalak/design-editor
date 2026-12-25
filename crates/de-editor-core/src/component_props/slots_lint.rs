//! Slot content that shows a component the slot does not list as preferred
//! (#376). A hint, not an error: any content may go into a slot.

use jian_ops_schema::node::PenNode;
use serde_json::{Map, Value};

use super::check::PropsContext;
use super::slots::owned_target;
use crate::instance_anchor::locate_path;
use crate::instance_descendants::{owns_children, PATH_SEPARATOR};

/// One instance in a slot whose component is not preferred there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NonPreferredContent {
    /// The page-tree instance that holds the content.
    pub instance_id: String,
    pub slot: String,
    /// The node in the slot.
    pub content_id: String,
    pub component_id: String,
    pub preferred: Vec<String>,
}

/// Every non-preferred component in the slots of the document, in document
/// order. Slots without a preferred list accept anything, and content that
/// is no component (a text, a frame) is never reported; the instances in a
/// frame are.
pub fn non_preferred_content(context: PropsContext<'_>) -> Vec<NonPreferredContent> {
    let mut out = Vec::new();
    super::edit::for_each_node(context.doc, &mut |node| {
        let PenNode::Ref(reference) = node else {
            return;
        };
        let Some(descendants) = &reference.descendants else {
            return;
        };
        let id = &reference.base.id;
        check_instance(context, node, id, &mut out);
        // Instances in the content may have filled slots of their own.
        crate::instance_ids::for_each_owned_node(descendants, &mut |owned, _| {
            if owned_target(owned).is_none() || !owned.contains_key("descendants") {
                return;
            }
            if let Ok(nested) = serde_json::from_value(Value::Object(owned.clone())) {
                check_instance(context, &nested, id, &mut out);
            }
        });
    });
    out
}

fn check_instance(
    context: PropsContext<'_>,
    instance: &PenNode,
    reported: &str,
    out: &mut Vec<NonPreferredContent>,
) {
    let PenNode::Ref(reference) = instance else {
        return;
    };
    for (path, entry) in reference.descendants.iter().flatten() {
        if !owns_children(entry) {
            continue;
        }
        let slot_of = |component: &str, key: &str| {
            let master = context.master(component).ok()?;
            context.slots(master).into_iter().find(|s| s.key == key)
        };
        // The instance's own slot, else the slot of a nested instance.
        let slot = slot_of(&reference.target, path).or_else(|| {
            let (prefix, key) = path.rsplit_once(PATH_SEPARATOR)?;
            slot_of(&locate_path(context.doc, instance, prefix)?.component?, key)
        });
        let Some(slot) = slot.filter(|slot| !slot.preferred.is_empty()) else {
            continue;
        };
        let children = entry.get("children").and_then(Value::as_array);
        for node in children.into_iter().flatten().filter_map(Value::as_object) {
            each_instance(node, &mut |content, component| {
                if !context.is_preferred(&slot.preferred, component) {
                    out.push(NonPreferredContent {
                        instance_id: reported.to_string(),
                        slot: slot.name.clone(),
                        content_id: content.to_string(),
                        component_id: component.to_string(),
                        preferred: slot.preferred.clone(),
                    });
                }
            });
        }
    }
}

/// The outermost instances at or below `node`, as `(id, component)`.
fn each_instance(node: &Map<String, Value>, visit: &mut dyn FnMut(&str, &str)) {
    if let Some(component) = owned_target(node) {
        let id = crate::instance_ids::json_node_id(node).unwrap_or_default();
        visit(id, component);
        return;
    }
    let children = node.get("children").and_then(Value::as_array);
    for child in children.into_iter().flatten().filter_map(Value::as_object) {
        each_instance(child, visit);
    }
}
