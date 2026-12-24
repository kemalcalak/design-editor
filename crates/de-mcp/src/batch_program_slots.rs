//! Slots in `batch_design` (#376): `slots` on an inserted instance,
//! `U(instance, {slots:{…}})` and `I("instanceId/slotName", …)`.
//!
//! ```text
//! card=I(page,{type:"ref",ref:"Card",slots:{actions:[{type:"ref",ref:"Button"}]}})
//! more=I(card+"/actions",{type:"ref",ref:"Button",props:{label:"More"}})
//! U(card,{slots:{actions:null}})
//! ```
//!
//! `slots` is input only: the document stores the content under the slot
//! frame's `descendants` entry. The node schema has no such field, so while
//! a node body is parsed its slots ride in a reserved `descendants` entry
//! ([`carry_slots`]); [`take_slots`] takes them out before the node goes
//! anywhere, and each becomes one `SlotWrite` after its instance exists.
//! Content nodes pass the same steps as any inserted node, and may fill
//! slots of their own.

use de_editor_core::component_props::{SlotEdit, SlotWrite};
use de_editor_core::shared_state::SharedState;
use de_editor_core::{ComponentPropertyCommand, EditorCommand, PenNodeExt, PropsContext};
use jian_ops_schema::node::PenNode;
use serde_json::{Map, Value};

use super::batch_program::{ProgramCtx, Result};
use super::batch_program_error::ProgramError;
use super::batch_program_instance::settle_program_instances;
use super::batch_program_parse::parse_node_value;
use super::batch_program_resolve::lookup_id;

const SLOTS_KEY: &str = "slots";
/// The `descendants` key that carries `slots` through parsing. No node id
/// holds an `@`, and it never leaves this module's callers.
const CARRIER_KEY: &str = "@slots";

/// An inserted instance's slots: its place in the inserted forest
/// (pre-order, as ids are assigned) and the JSON it was given.
pub(crate) type TakenSlots = Vec<(usize, Value)>;

fn is_instance(node: &Map<String, Value>) -> bool {
    node.get("type").and_then(Value::as_str) == Some("ref")
}

/// Move `slots` of every instance in the tree `node` into its carrier.
pub(crate) fn carry_slots(node: &mut Value) {
    let Value::Object(map) = node else {
        return;
    };
    if is_instance(map) {
        if let Some(slots) = map.remove(SLOTS_KEY) {
            let descendants = map
                .entry("descendants")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(descendants) = descendants {
                descendants.insert(CARRIER_KEY.into(), slots);
            }
        }
    }
    if let Some(Value::Array(children)) = map.get_mut("children") {
        children.iter_mut().for_each(carry_slots);
    }
}

/// An instance in an insert payload whose `slots` nothing will fill: on a
/// tool without a document, or inside `descendants`.
pub(crate) fn unresolved_slots(node: &Value) -> Option<String> {
    let map = node.as_object()?;
    if is_instance(map) && map.contains_key(SLOTS_KEY) {
        let text = |key: &str| map.get(key).and_then(Value::as_str);
        return Some(text("id").or(text("ref")).unwrap_or_default().to_string());
    }
    let children = map.get("children").and_then(Value::as_array);
    let owned = map.get("descendants").and_then(Value::as_object);
    children
        .into_iter()
        .flatten()
        .chain(
            owned
                .into_iter()
                .flatten()
                .filter(|(key, _)| *key != CARRIER_KEY)
                .map(|(_, entry)| entry),
        )
        .find_map(unresolved_slots)
}

/// Take the carried slots out of a parsed forest.
pub(crate) fn take_slots(nodes: &mut [PenNode]) -> TakenSlots {
    fn walk(nodes: &mut [PenNode], next: &mut usize, taken: &mut TakenSlots) {
        for node in nodes {
            let at = *next;
            *next += 1;
            if let PenNode::Ref(reference) = node {
                if let Some(descendants) = reference.descendants.as_mut() {
                    taken.extend(descendants.remove(CARRIER_KEY).map(|slots| (at, slots)));
                    if descendants.is_empty() {
                        reference.descendants = None;
                    }
                }
            }
            if let Some(children) = node.children_mut() {
                walk(children, next, taken);
            }
        }
    }
    let mut taken = Vec::new();
    walk(nodes, &mut 0, &mut taken);
    taken
}

/// Fill the slots of instances the line inserted into the page. `map` is
/// the forest's authored → final ids, in the same order.
pub(crate) fn fill_taken(
    taken: TakenSlots,
    map: &[(String, String)],
    ctx: &mut ProgramCtx,
) -> Result<()> {
    for (at, slots) in taken {
        if let Some((_, instance)) = map.get(at) {
            fill_all(instance, "", &slots, ctx)?;
        }
    }
    Ok(())
}

/// Fill the slots of instances the line put into the content of
/// `instance`, next to the node at `sibling`.
pub(crate) fn fill_owned(
    taken: TakenSlots,
    map: &[(String, String)],
    instance: &str,
    sibling: &str,
    ctx: &mut ProgramCtx,
) -> Result<()> {
    let prefix = sibling
        .rsplit_once('/')
        .map_or(String::new(), |(prefix, _)| format!("{prefix}/"));
    for (at, slots) in taken {
        if let Some((_, node)) = map.get(at) {
            fill_all(instance, &format!("{prefix}{node}"), &slots, ctx)?;
        }
    }
    Ok(())
}

/// Write `{name: [nodes] | null}` to the slots of `instance`, or of the
/// instance at `nested` inside it.
fn fill_all(instance: &str, nested: &str, slots: &Value, ctx: &mut ProgramCtx) -> Result<()> {
    let Value::Object(slots) = slots else {
        return Err(ProgramError::InvalidValue(
            "slots must be an object of slot name to an array of nodes".into(),
        ));
    };
    for (name, content) in slots {
        let path = if nested.is_empty() {
            name.clone()
        } else {
            format!("{nested}/{name}")
        };
        match content {
            Value::Null => write_slot(instance, &path, SlotEdit::Reset, ctx)?,
            Value::Array(items) => {
                let nodes = items
                    .iter()
                    .map(|item| parse_node_value(item.clone(), ctx.post_process, false))
                    .collect::<Result<Vec<PenNode>>>()?;
                put_content(instance, &path, nodes, false, ctx)?;
            }
            _ => {
                return Err(ProgramError::InvalidValue(format!(
                    "slots.{name} must be an array of nodes, or null for the default content"
                )))
            }
        }
    }
    Ok(())
}

/// Put parsed nodes into a slot; `add` keeps what the instance shows in it
/// already. Returns the first node's path inside the instance.
fn put_content(
    instance: &str,
    slot: &str,
    mut nodes: Vec<PenNode>,
    add: bool,
    ctx: &mut ProgramCtx,
) -> Result<Option<String>> {
    let taken = take_slots(&mut nodes);
    let map = ctx.remap(&mut nodes)?;
    settle_program_instances(&mut nodes, &map, ctx)?;
    let edit = if add {
        SlotEdit::Insert { nodes, index: None }
    } else {
        SlotEdit::Fill(nodes)
    };
    write_slot(instance, slot, edit, ctx)?;
    let context = ctx.props_context();
    let key = context
        .instance_node(instance)
        .and_then(|node| context.instance_slot(node, slot))
        .map(|slot| slot.key)
        .map_err(|error| ProgramError::InvalidValue(error.to_string()))?;
    fill_owned(taken, &map, instance, &key, ctx)?;
    let prefix = key
        .rsplit_once('/')
        .map_or(String::new(), |(prefix, _)| format!("{prefix}/"));
    Ok(map.first().map(|(_, first)| format!("{prefix}{first}")))
}

fn write_slot(instance: &str, slot: &str, edit: SlotEdit, ctx: &mut ProgramCtx) -> Result<()> {
    let command = ComponentPropertyCommand::Slot(SlotWrite {
        node_id: instance.to_string(),
        slot: slot.to_string(),
        edit,
    });
    command
        .check(ctx.props_context())
        .map_err(|error| ProgramError::InvalidValue(error.to_string()))?;
    ctx.emit(
        EditorCommand::ComponentProperty(Box::new(command)),
        &format!("Slot write failed for: {instance}/{slot}"),
    )
}

/// The instance a path walks into and what is left inside it, authored ids
/// followed to the final ones. `None` when no instance is on the path.
pub(crate) fn instance_path(path: &str, ctx: &ProgramCtx) -> Option<(String, String)> {
    let context = ctx.props_context();
    let translated: Vec<String> = path.split('/').map(|s| lookup_id(s, &ctx.alias)).collect();
    let mut found = [path.to_string(), translated.join("/")]
        .into_iter()
        .filter_map(|path| {
            de_editor_core::instance_anchor::split_instance_path(ctx.sim.active_children(), &path)
        })
        .collect::<Vec<_>>();
    // As written, unless only the final ids name a slot.
    let hit = found
        .iter()
        .position(|(instance, rest)| context.instance_slot(instance, rest).is_ok())
        .unwrap_or(0);
    (!found.is_empty()).then(|| {
        let (instance, rest) = found.swap_remove(hit);
        (instance.id_str().to_string(), rest)
    })
}

/// `binding=I("instanceId/slotName", data)`: add a node to a slot by name.
/// The first one replaces the master's default content.
pub(crate) fn execute_slot_insert(
    binding: &str,
    node: PenNode,
    instance: &str,
    slot: &str,
    ctx: &mut ProgramCtx,
) -> Result<()> {
    let path = put_content(instance, slot, vec![node], true, ctx)?
        .ok_or(ProgramError::ProducedNoNode("Insert"))?;
    ctx.bind(binding, &format!("{instance}/{path}"));
    Ok(())
}

/// `U(instance, {slots:{…}})`: each named slot shows exactly the nodes
/// given, `null` its default again; the others stay. `nested` is the path of
/// an instance inside `instance`. True when the patch held nothing else.
pub(crate) fn emit_slots_update(
    instance: &str,
    nested: &str,
    value: &mut Value,
    ctx: &mut ProgramCtx,
) -> Result<bool> {
    let Some(slots) = value.as_object_mut().and_then(|map| map.remove(SLOTS_KEY)) else {
        return Ok(false);
    };
    fill_all(instance, nested, &slots, ctx)?;
    Ok(value.as_object().is_none_or(Map::is_empty))
}

/// Whether DSL text names a `slots` key, quoted or not.
pub(crate) fn mentions_slots(operations: &str) -> bool {
    operations.match_indices(SLOTS_KEY).any(|(at, word)| {
        operations[at + word.len()..]
            .trim_start_matches(['"', '\''])
            .trim_start()
            .starts_with(':')
    })
}

/// Run a line that fills slots as a whole: it inserts first and fills after,
/// so a slot that is refused takes the insert back with it.
pub(crate) fn whole_line(
    line: &str,
    ctx: &mut ProgramCtx,
    run: fn(&str, &mut ProgramCtx) -> Result<()>,
) -> Result<()> {
    if !mentions_slots(line) {
        return run(line, ctx);
    }
    let sim: SharedState = ctx.sim.clone();
    let commands = ctx.commands.len();
    let (bindings, results) = (ctx.bindings.clone(), ctx.results.clone());
    let (alias, roots) = (ctx.alias.clone(), ctx.replaceable_empty_root_ids.clone());
    let result = run(line, ctx);
    if result.is_err() {
        ctx.sim = sim;
        ctx.commands.truncate(commands);
        ctx.bindings = bindings;
        ctx.results = results;
        ctx.alias = alias;
        ctx.replaceable_empty_root_ids = roots;
    }
    result
}

/// The nodes of a slot's default content as `upsert_component_property`
/// takes them: a JSON array, ids optional.
pub(crate) fn parse_default_content(raw: &str) -> Result<Value> {
    let invalid = |message: &str| ProgramError::InvalidValue(message.into());
    let Value::Array(items) = super::batch_program_parse::parse_json_arg(raw)? else {
        return Err(invalid("a slot's default is a JSON array of nodes"));
    };
    let mut nodes = items
        .into_iter()
        .map(|item| parse_node_value(item, false, false))
        .collect::<Result<Vec<PenNode>>>()?;
    if !take_slots(&mut nodes).is_empty() {
        return Err(invalid(
            "a slot's default cannot fill slots; add it, then fill them with batch_design",
        ));
    }
    serde_json::to_value(nodes).map_err(|error| ProgramError::InvalidNode(error.to_string()))
}

impl ProgramCtx {
    /// The simulated document as the component-property checks read it.
    pub(crate) fn props_context(&self) -> PropsContext<'_> {
        PropsContext {
            doc: &self.sim.doc,
            components: &self.sim.components,
        }
    }
}

/// `update_node` with `data.slots` on an instance (`instanceId`, or
/// `instanceId/nestedId`): the slots become their own writes, ahead of
/// whatever else `data` patches (handled by `rest`). `None` when `data` has
/// no `slots`.
pub(crate) fn update_node_slots(
    snapshot: Option<&super::component_property_tools::PropsSnapshot>,
    node_id: &de_editor_core::NodeId,
    args: &std::collections::BTreeMap<String, String>,
    rest: impl FnOnce(&std::collections::BTreeMap<String, String>) -> super::ToolOutcome,
) -> Option<super::ToolOutcome> {
    use super::{ToolErrorCode, ToolOutcome};
    let mut data: Value = serde_json::from_str(args.get("data")?).ok()?;
    data.get(SLOTS_KEY)?;
    let invalid = |message: String| ToolOutcome::Err(ToolErrorCode::InvalidArgument, message);
    let Some(state) = snapshot.map(|snapshot| snapshot.state()) else {
        return Some(invalid(
            "slots need the document; use batch_design U(id, {slots:{…}})".into(),
        ));
    };
    let page = super::batch_page::optional_page_id(args);
    let mut ctx = ProgramCtx::from_shared(state, page);
    let node_id = node_id.as_str();
    let (instance, nested) = node_id.split_once('/').unwrap_or((node_id, ""));
    let only_slots = match emit_slots_update(instance, nested, &mut data, &mut ctx) {
        Ok(only_slots) => only_slots,
        Err(error) => return Some(invalid(error.to_string())),
    };
    let mut commands = ctx.commands;
    let mut out = std::collections::BTreeMap::from([("wrote".to_string(), "true".to_string())]);
    if !only_slots {
        let mut forwarded = args.clone();
        forwarded.insert("data".into(), data.to_string());
        match rest(&forwarded) {
            ToolOutcome::OkWithCommand(more, command) => {
                out.extend(more);
                match command {
                    EditorCommand::Batch { commands: inner } => commands.extend(inner),
                    other => commands.push(other),
                }
            }
            other => return Some(other),
        }
    }
    Some(match commands.len() {
        0 => ToolOutcome::Ok(out),
        1 => ToolOutcome::OkWithCommand(out, commands.remove(0)),
        _ => ToolOutcome::OkWithCommand(out, EditorCommand::Batch { commands }),
    })
}

#[cfg(test)]
#[path = "batch_program_slots_tests.rs"]
mod tests;
