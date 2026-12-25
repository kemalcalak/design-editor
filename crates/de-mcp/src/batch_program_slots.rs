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
//! ([`carry_slots`]); [`take_slots`] takes them out and [`fill_in_hand`]
//! fills them while the line still holds the node, so an instance and its
//! content are one write. Content nodes pass the same steps as any inserted
//! node, and may fill slots of their own. Slots of an instance that exists
//! are one `SlotWrite` each.

use de_editor_core::component_props::{SlotEdit, SlotWrite};
use de_editor_core::shared_state::SharedState;
use de_editor_core::{ComponentPropertyCommand, EditorCommand, NodeId, PenNodeExt, PropsContext};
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

/// `slots` nobody will fill, with the id or component of the node that
/// names them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StraySlots {
    /// On an instance where nothing resolves the names: a tool without a
    /// document, or inside `descendants`.
    Unresolved(String),
    /// On a node that is no instance.
    NoInstance(String),
}

impl std::fmt::Display for StraySlots {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unresolved(instance) => write!(
                f,
                "slots on instance {instance} cannot be filled here: write it with batch_design I(parent, {{\"type\":\"ref\",…,\"slots\":{{…}}}}), or update_node data.slots; \
                 inside descendants, use the outer instance's slots"
            ),
            Self::NoInstance(node) => write!(
                f,
                "node {node} has no slots: only an instance (type \"ref\") does"
            ),
        }
    }
}

/// The first stray `slots` in a node payload, or in the children and
/// overrides of a patch.
pub(crate) fn stray_slots(node: &Value) -> Option<StraySlots> {
    let map = node.as_object()?;
    if map.contains_key(SLOTS_KEY) {
        let text = |key: &str| map.get(key).and_then(Value::as_str);
        let name = |keys: [&str; 2]| {
            let named = keys.into_iter().find_map(text);
            named.unwrap_or_default().to_string()
        };
        return Some(if is_instance(map) {
            StraySlots::Unresolved(name(["id", "ref"]))
        } else {
            StraySlots::NoInstance(name(["id", "type"]))
        });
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
        .find_map(stray_slots)
}

/// Refuse a payload with [`stray_slots`].
pub(crate) fn refuse_stray_slots(node: &Value) -> Result<()> {
    match stray_slots(node) {
        Some(stray) => Err(ProgramError::InvalidValue(stray.to_string())),
        None => Ok(()),
    }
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

/// Fill the taken slots of `nodes` before they go anywhere, so the line
/// writes once. The nodes have their final ids and masters; `around` are the
/// components they will stand in. Returns the slots that have to wait: a
/// line that brings a component of its own fills after it is registered.
pub(crate) fn fill_in_hand(
    nodes: &mut [PenNode],
    taken: TakenSlots,
    around: &[String],
    ctx: &mut ProgramCtx,
) -> Result<TakenSlots> {
    if taken.is_empty() || nodes.iter().any(brings_component) {
        return Ok(taken);
    }
    let mut taken = taken.into_iter().peekable();
    fill_walk(nodes, &mut 0, &mut taken, around, ctx)?;
    Ok(Vec::new())
}

/// [`fill_in_hand`] for nodes that go under `parent` on the page.
pub(crate) fn fill_page_nodes(
    nodes: &mut [PenNode],
    taken: TakenSlots,
    parent: &NodeId,
    ctx: &mut ProgramCtx,
) -> Result<TakenSlots> {
    if taken.is_empty() {
        return Ok(taken);
    }
    let around = ctx.sim.components_holding(parent);
    fill_in_hand(nodes, taken, &around, ctx)
}

fn brings_component(node: &PenNode) -> bool {
    let own = matches!(node, PenNode::Frame(frame)
        if frame.reusable == Some(true) || frame.component_set.is_some());
    own || node.children().into_iter().flatten().any(brings_component)
}

fn fill_walk(
    nodes: &mut [PenNode],
    next: &mut usize,
    taken: &mut std::iter::Peekable<std::vec::IntoIter<(usize, Value)>>,
    around: &[String],
    ctx: &mut ProgramCtx,
) -> Result<()> {
    for node in nodes {
        let at = *next;
        *next += 1;
        if let Some((_, slots)) = taken.next_if(|(index, _)| *index == at) {
            for (name, content) in slot_entries(&slots)? {
                let edit = match content {
                    None => SlotEdit::Reset,
                    Some(items) => SlotEdit::Fill(prepare_content(items, ctx)?),
                };
                *node = ctx
                    .props_context()
                    .fill_slot(node, name, &edit, || around.to_vec())
                    .map_err(|error| ProgramError::InvalidValue(error.to_string()))?;
            }
        }
        if let Some(children) = node.children_mut() {
            fill_walk(children, next, taken, around, ctx)?;
        }
    }
    Ok(())
}

/// A slot's name and what goes into it, `None` for a reset.
type SlotEntry<'a> = (&'a String, Option<&'a Vec<Value>>);

/// The entries of `{name: [nodes] | null}`.
fn slot_entries<'a>(slots: &'a Value) -> Result<Vec<SlotEntry<'a>>> {
    let Value::Object(slots) = slots else {
        return Err(ProgramError::InvalidValue(
            "slots must be an object of slot name to an array of nodes".into(),
        ));
    };
    let entry = |(name, content): (&'a String, &'a Value)| match content {
        Value::Null => Ok((name, None)),
        Value::Array(items) => Ok((name, Some(items))),
        _ => Err(ProgramError::InvalidValue(format!(
            "slots.{name} must be an array of nodes, or null for the default content"
        ))),
    };
    slots.iter().map(entry).collect()
}

/// Slot content from its JSON: parsed, with fresh ids, and slots of its own
/// filled.
fn prepare_content(items: &[Value], ctx: &mut ProgramCtx) -> Result<Vec<PenNode>> {
    let mut nodes = items
        .iter()
        .map(|item| parse_node_value(item.clone(), ctx.post_process, false))
        .collect::<Result<Vec<PenNode>>>()?;
    settle_content(&mut nodes, ctx)?;
    Ok(nodes)
}

/// The steps of [`prepare_content`] after parsing; the first node's id.
fn settle_content(nodes: &mut [PenNode], ctx: &mut ProgramCtx) -> Result<Option<String>> {
    let taken = take_slots(nodes);
    let map = ctx.remap(nodes)?;
    settle_program_instances(nodes, &map, ctx)?;
    if nodes.iter().any(brings_component) {
        return Err(ProgramError::InvalidValue(
            "a component cannot be made inside a slot; insert it on the page first".into(),
        ));
    }
    // Whatever these slots get is checked again with the content around it.
    fill_in_hand(nodes, taken, &[], ctx)?;
    Ok(map.into_iter().next().map(|(_, first)| first))
}

/// Fill the slots [`fill_in_hand`] left, on the instances the line
/// inserted into the page. `map` is the forest's authored → final ids, in
/// the same order.
pub(crate) fn fill_inserted(
    waiting: TakenSlots,
    map: &[(String, String)],
    ctx: &mut ProgramCtx,
) -> Result<()> {
    for (at, slots) in waiting {
        if let Some((_, instance)) = map.get(at) {
            write_slots(instance, "", &slots, ctx)?;
        }
    }
    Ok(())
}

/// Write `{name: [nodes] | null}` to the slots of `instance`, or of the
/// instance at `nested` inside it.
fn write_slots(instance: &str, nested: &str, slots: &Value, ctx: &mut ProgramCtx) -> Result<()> {
    for (name, content) in slot_entries(slots)? {
        let path = if nested.is_empty() {
            name.clone()
        } else {
            format!("{nested}/{name}")
        };
        let edit = match content {
            None => SlotEdit::Reset,
            Some(items) => SlotEdit::Fill(prepare_content(items, ctx)?),
        };
        write_slot(instance, &path, edit, ctx)?;
    }
    Ok(())
}

fn write_slot(instance: &str, slot: &str, edit: SlotEdit, ctx: &mut ProgramCtx) -> Result<()> {
    let command = ComponentPropertyCommand::Slot(SlotWrite {
        node_id: instance.to_string(),
        slot: slot.to_string(),
        edit,
    });
    let emitted = ctx.emit(
        EditorCommand::ComponentProperty(Box::new(command.clone())),
        &format!("Slot write failed for: {instance}/{slot}"),
    );
    // The apply plans the write as the check does, and only says no.
    emitted.map_err(|refused| match command.check(ctx.props_context()) {
        Err(reason) => ProgramError::InvalidValue(reason.to_string()),
        Ok(()) => refused,
    })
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

/// Refuse a path that means both a node and a slot: `path` led to the node
/// with id `slotName`, while that slot of the instance binds another frame.
pub(crate) fn refuse_ambiguous_path(path: &str, ctx: &ProgramCtx) -> Result<()> {
    let Some((instance, rest)) = instance_path(path, ctx) else {
        return Ok(());
    };
    let context = ctx.props_context();
    let slot = context
        .instance_node(&instance)
        .and_then(|node| context.instance_slot(node, &rest));
    match slot {
        Ok(slot) if slot.key != rest => Err(ProgramError::InvalidValue(format!(
            "{path:?} is both a node and slot {:?} of {instance}: fill the slot with I(\"{instance}/{}\", …) or slots:{{…}}; to add to the node, use U or R on it",
            slot.name, slot.key
        ))),
        _ => Ok(()),
    }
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
    let mut nodes = vec![node];
    let first = settle_content(&mut nodes, ctx)?.ok_or(ProgramError::ProducedNoNode("Insert"))?;
    write_slot(instance, slot, SlotEdit::Insert { nodes, index: None }, ctx)?;
    let context = ctx.props_context();
    let key = context
        .instance_node(instance)
        .and_then(|node| context.instance_slot(node, slot))
        .map(|slot| slot.key)
        .map_err(|error| ProgramError::InvalidValue(error.to_string()))?;
    // The content stands beside the slot's frame.
    let path = match key.rsplit_once('/') {
        Some((prefix, _)) => format!("{instance}/{prefix}/{first}"),
        None => format!("{instance}/{first}"),
    };
    ctx.bind(binding, &path);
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
    write_slots(instance, nested, &slots, ctx)?;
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

/// What a line that fills slots needs to be taken back.
pub(crate) struct LineStart {
    /// The simulation before `commands[after..]`, shared until the first
    /// write: one copy for the whole program.
    base: SharedState,
    after: usize,
}

/// Run a line that fills slots as a whole: when it fails after a write, the
/// simulation goes back to where the line began.
pub(crate) fn whole_line(
    line: &str,
    ctx: &mut ProgramCtx,
    run: fn(&str, &mut ProgramCtx) -> Result<()>,
) -> Result<()> {
    if !mentions_slots(line) {
        return run(line, ctx);
    }
    let commands = ctx.commands.len();
    if ctx.line_start.is_none() {
        ctx.line_start = Some(LineStart {
            base: ctx.sim.clone(),
            after: commands,
        });
    }
    let warnings = ctx.warnings.len();
    let roots = ctx.replaceable_empty_root_ids.clone();
    ctx.line_aliases = Some(Vec::new());
    let result = run(line, ctx);
    let aliases = ctx.line_aliases.take().unwrap_or_default();
    if result.is_err() {
        ctx.warnings.truncate(warnings);
        ctx.replaceable_empty_root_ids = roots;
        for authored in aliases {
            ctx.alias.remove(&authored);
        }
        if ctx.commands.len() > commands {
            ctx.commands.truncate(commands);
            ctx.replay();
        }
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
    /// Build the simulation again from the recorded commands.
    fn replay(&mut self) {
        let Some(start) = &self.line_start else {
            return;
        };
        self.sim = start.base.clone();
        self.sim.begin_write_run();
        for command in &self.commands[start.after..] {
            self.sim.apply(command.clone());
        }
    }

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
    let raw = args.get("data").filter(|raw| raw.contains(SLOTS_KEY))?;
    let mut data: Value = serde_json::from_str(raw).ok()?;
    let invalid = |message: String| ToolOutcome::Err(ToolErrorCode::InvalidArgument, message);
    let named = data.as_object_mut()?.remove(SLOTS_KEY);
    if let Some(stray) = stray_slots(&data) {
        return Some(invalid(stray.to_string()));
    }
    data[SLOTS_KEY] = named?;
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
    if !ctx.warnings.is_empty() {
        out.insert(
            "warnings".into(),
            Value::from(ctx.warnings.clone()).to_string(),
        );
    }
    if !only_slots {
        let mut forwarded = args.clone();
        forwarded.insert("data".into(), data.to_string());
        match rest(&forwarded) {
            ToolOutcome::OkWithCommand(mut more, command) => {
                if let (Some(own), Some(rest)) = (out.get("warnings"), more.get_mut("warnings")) {
                    *rest = join_lists(own, rest);
                }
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

/// Two JSON arrays as one.
fn join_lists(first: &str, second: &str) -> String {
    let list = |raw: &str| serde_json::from_str::<Vec<Value>>(raw).unwrap_or_default();
    Value::from([list(first), list(second)].concat()).to_string()
}

#[cfg(test)]
#[path = "batch_program_slots_tests.rs"]
mod tests;
