//! One expanded instance against its master: the `ref` that resolves to
//! exactly the expanded frame.
//!
//! Layers are paired by the Figma layer they came from. Every field that
//! differs becomes a `descendants` patch; then the patches a property would
//! write move into `props`.

use super::master::{
    json, plain_text, put_children, shown_value, take_children, Master, Masters, Patch, BARE_KEY,
    BASE_KEY,
};
use super::report::{Flat, Report, Row};
use super::source::Assigned;
use super::{ComponentLinks, InstanceSource};
use crate::node_build::ref_node;
use de_editor_core::component_props::find_in_subtree;
use de_editor_core::instance_descendants::is_replacement;
use de_editor_core::instance_override::INSTANCE_DIRECT_PROPS;
use de_editor_core::PenNodeExt;
use jian_ops_schema::component_props::BindingField;
use jian_ops_schema::constraints::Constraints;
use jian_ops_schema::node::{PenNode, PenNodeBase, RefNode};
use serde_json::Value;
use std::collections::BTreeMap;
use std::rc::Rc;

/// The value a bound layer of the instance shows.
struct Seen {
    property: usize,
    layer: String,
    field: BindingField,
    /// The property value that would show it.
    value: Value,
    /// The field as the layer holds it; differs from `value` for styled text.
    raw: Value,
}

struct Differ<'a> {
    master: &'a Master,
    masters: &'a Masters,
    links: &'a ComponentLinks,
    patches: Vec<(String, Patch)>,
    seen: Vec<Seen>,
}

/// The `ref` for the expanded instance `frame`. `frame` is left as it was.
pub(super) fn instance_ref(
    frame: &mut PenNode,
    source: &InstanceSource,
    links: &ComponentLinks,
    masters: &Masters,
    report: &mut Report,
) -> Result<PenNode, Flat> {
    let master = masters.get(&source.component).ok_or(Flat::NoMaster)?;
    let component = &links.components[source.component];
    let mut differ = Differ {
        master,
        masters,
        links,
        patches: Vec::new(),
        seen: Vec::new(),
    };
    let flow = frame.is_auto_layout_container() || master.frame.is_auto_layout_container();
    let mut children = take_children(frame);
    let base = std::mem::take(frame.base_mut());
    let look = if *frame == master.bare {
        Ok(Patch::new())
    } else {
        master
            .json(BARE_KEY, &master.bare)
            .and_then(|bare| Ok(own_patch(&bare, &json(frame)?)))
    };
    let aligned = differ.children(
        &master.children,
        children.as_deref_mut().unwrap_or_default(),
        flow,
    );
    let own = json(&base);
    let id = base.id.clone();
    let instance_base = direct_base(&base);
    *frame.base_mut() = base;
    put_children(frame, children);
    if !aligned? {
        return Err(Flat::Structure);
    }

    let mut top = look?;
    let own = own?;
    let master_base = master.json(BASE_KEY, master.frame.base())?;
    for (key, value) in own_patch(&master_base, &own) {
        // A field the instance itself carries wins over `top`, which only has
        // to clear (`null`) what the master alone has.
        if !is_direct(&key) || !own.contains_key(&key) {
            top.insert(key, value);
        }
    }
    if holds_image(&top) {
        return Err(Flat::Image);
    }
    let Differ { patches, seen, .. } = differ;
    let mut descendants: BTreeMap<String, Patch> = patches.into_iter().collect();
    if !top.is_empty() {
        descendants.insert(component.id.clone(), top);
    }
    let props = move_into_props(source, master, links, seen, &mut descendants, report);
    let descendants: BTreeMap<String, Value> = descendants
        .into_iter()
        .filter(|(_, patch)| !patch.is_empty())
        .map(|(key, patch)| (key, Value::Object(patch)))
        .collect();

    let mut instance = ref_node(
        PenNodeBase {
            id,
            ..instance_base
        },
        component.id.clone(),
    );
    if let PenNode::Ref(reference) = &mut instance {
        reference.variant = component.variant.clone();
        reference.props = (!props.is_empty()).then(|| props.into_iter().collect());
        reference.descendants = (!descendants.is_empty()).then_some(descendants);
    }
    Ok(instance)
}

/// The base fields an instance carries itself (`INSTANCE_DIRECT_PROPS`); the
/// others are overrides of the master's.
fn direct_base(base: &PenNodeBase) -> PenNodeBase {
    PenNodeBase {
        id: String::new(),
        name: base.name.clone(),
        x: base.x,
        y: base.y,
        rotation: base.rotation,
        opacity: base.opacity.clone(),
        enabled: base.enabled.clone(),
        visible: base.visible,
        locked: base.locked,
        flip_x: base.flip_x,
        flip_y: base.flip_y,
        mask_type: base.mask_type,
        blend_mode: base.blend_mode.clone(),
        theme: base.theme.clone(),
        ..PenNodeBase::default()
    }
}

/// Whether a patch names image bytes. A node shares them with every other
/// use; a patch is plain JSON and would copy them per instance.
fn holds_image(patch: &Patch) -> bool {
    fn walk(value: &Value) -> bool {
        match value {
            Value::String(text) => text.starts_with("__blob:") || text.starts_with("__hash:"),
            Value::Array(items) => items.iter().any(walk),
            Value::Object(map) => map.values().any(walk),
            _ => false,
        }
    }
    patch.values().any(walk)
}

/// The fields that differ between two nodes, `null` where only the master
/// has one.
fn own_patch(master: &Patch, own: &Patch) -> Patch {
    let compared = |key: &str| !matches!(key, "id" | "type" | "children");
    let mut patch = Patch::new();
    for (key, value) in own {
        if compared(key) && master.get(key) != Some(value) {
            patch.insert(key.clone(), value.clone());
        }
    }
    for key in master.keys() {
        if compared(key) && !own.contains_key(key) {
            // Without the field a layer is visible, which the override of a
            // hidden one has to say.
            let absent = if key == "visible" {
                Value::Bool(true)
            } else {
                Value::Null
            };
            patch.insert(key.clone(), absent);
        }
    }
    patch
}

fn is_hidden(node: &PenNode) -> bool {
    node.base().visible == Some(false)
}

fn empty_map(value: Option<&Value>) -> Patch {
    match value {
        Some(Value::Object(map)) => map.clone(),
        _ => Patch::new(),
    }
}

/// `own` plus `null` for every name only the master sets.
fn props_over(master: &Patch, own: &Patch) -> Patch {
    let mut out: Patch = master
        .keys()
        .filter(|name| !own.contains_key(*name))
        .map(|name| (name.clone(), Value::Null))
        .collect();
    out.extend(
        own.iter()
            .map(|(name, value)| (name.clone(), value.clone())),
    );
    out
}

impl Differ<'_> {
    /// Pair two child lists. `false` when they do not line up: a layer the
    /// master has not, or another order.
    fn children(
        &mut self,
        master: &[PenNode],
        own: &mut [PenNode],
        flow: bool,
    ) -> Result<bool, Flat> {
        let origins: Vec<_> = own.iter().map(|node| self.links.origin(node)).collect();
        let mut next = 0;
        for node in master {
            let origin = self.links.origin(node);
            if next < own.len() && origins[next] == origin {
                self.pair(node, &mut own[next])?;
                next += 1;
            } else if origins[next..].contains(&origin) || node.base().mask_type.is_some() {
                return Ok(false);
            } else {
                self.missing(node, flow)?;
            }
        }
        Ok(next == own.len())
    }

    /// A layer of the master that the instance does not show.
    fn missing(&mut self, node: &PenNode, flow: bool) -> Result<(), Flat> {
        self.see(node, |field| {
            (*field == BindingField::Visible).then_some(Value::Bool(false))
        });
        if is_hidden(node) {
            return Ok(());
        }
        let base = node.base();
        let in_flow = (flow || self.links.is_in_flow(node)) && base.constraints.is_none();
        let driven = self.master.driven.get(node.id_str());
        let is_switched = driven
            .into_iter()
            .flatten()
            .any(|(_, field)| *field == BindingField::Visible);
        if in_flow && is_switched {
            return Err(Flat::HiddenInFlow);
        }
        let mut patch = Patch::from_iter([("visible".to_string(), Value::Bool(false))]);
        // See `leave_flow`.
        if base.constraints.is_none() {
            if let Ok(value) = serde_json::to_value(Constraints::default()) {
                patch.insert("constraints".into(), value);
            }
        }
        for (key, value) in [("x", base.x), ("y", base.y)] {
            if value.is_none() {
                patch.insert(key.into(), Value::from(0.0));
            }
        }
        self.patches.push((node.id_str().to_string(), patch));
        Ok(())
    }

    fn pair(&mut self, master: &PenNode, own: &mut PenNode) -> Result<(), Flat> {
        if std::mem::discriminant(master) != std::mem::discriminant(own) {
            return self.replace(master, own);
        }
        if matches!(master, PenNode::Ref(_)) {
            // Most nested instances are the master's, unchanged.
            let id = std::mem::replace(&mut own.base_mut().id, master.id_str().to_string());
            let unchanged = master == own;
            own.base_mut().id = id;
            if unchanged {
                self.see_shown(master, own);
                return Ok(());
            }
        }
        if let (PenNode::Ref(master_ref), PenNode::Ref(own_ref)) = (master, &*own) {
            return if self.nested(master, master_ref, own, own_ref)? {
                self.see_shown(master, own);
                Ok(())
            } else {
                self.replace(master, own)
            };
        }

        let mark = (self.patches.len(), self.seen.len());
        self.see_shown(master, own);
        let bare = self.master.shallow.get(master.id_str()).unwrap_or(master);
        let mut children = take_children(own);
        let id = std::mem::replace(&mut own.base_mut().id, master.id_str().to_string());
        let patch = if bare == own {
            Ok(Patch::new())
        } else {
            self.master
                .json(master.id_str(), bare)
                .and_then(|bare| Ok(own_patch(&bare, &json(own)?)))
        };
        own.base_mut().id = id;
        let flow = own.is_auto_layout_container() || master.is_auto_layout_container();
        let master_children = master.children().map_or(&[][..], Vec::as_slice);
        let inner = (self.patches.len(), self.seen.len());
        let aligned = self.children(
            master_children,
            children.as_deref_mut().unwrap_or_default(),
            flow,
        );
        put_children(own, children);
        let patch = patch?;
        if holds_image(&patch) {
            return Err(Flat::Image);
        }
        if !aligned? {
            if !is_hidden(own) {
                self.patches.truncate(mark.0);
                self.seen.truncate(mark.1);
                return self.replace(master, own);
            }
            // What a hidden layer holds cannot be seen.
            self.patches.truncate(inner.0);
            self.seen.truncate(inner.1);
        }
        if !patch.is_empty() {
            self.patches.push((master.id_str().to_string(), patch));
        }
        Ok(())
    }

    /// Swap the master's whole layer for the instance's.
    fn replace(&mut self, master: &PenNode, own: &PenNode) -> Result<(), Flat> {
        let mut entry = json(own)?;
        entry.remove("id");
        if holds_image(&entry) {
            return Err(Flat::Image);
        }
        self.patches.push((master.id_str().to_string(), entry));
        Ok(())
    }

    /// A nested instance on both sides. `false` when patches on the master's
    /// one cannot give the instance's: they only add to it.
    fn nested(
        &mut self,
        master: &PenNode,
        master_ref: &RefNode,
        own: &PenNode,
        own_ref: &RefNode,
    ) -> Result<bool, Flat> {
        let before = self.master.json(master.id_str(), master)?;
        let after = json(own)?;
        let mut patch = own_patch(&before, &after);
        patch.remove("descendants");
        if patch.contains_key("props") {
            let props = props_over(
                &empty_map(before.get("props")),
                &empty_map(after.get("props")),
            );
            patch.insert("props".into(), Value::Object(props));
        }
        if patch
            .keys()
            .any(|key| !matches!(key.as_str(), "ref" | "props" | "variant") && !is_direct(key))
        {
            return Ok(false);
        }

        let empty = BTreeMap::new();
        let old = master_ref.descendants.as_ref().unwrap_or(&empty);
        let new = own_ref.descendants.as_ref().unwrap_or(&empty);
        // Overrides of another component's layers find nothing to change.
        let same = master_ref.target == own_ref.target;
        let mut resets: BTreeMap<&str, Patch> = BTreeMap::new();
        for (key, entry) in old.iter().filter(|_| same) {
            let own = new.get(key);
            if own == Some(entry) {
                continue;
            }
            if is_replacement(entry) || own.is_some_and(is_replacement) {
                return Ok(false);
            }
            let (Some(entry), own) = (entry.as_object(), own.and_then(Value::as_object)) else {
                return Ok(false);
            };
            for field in entry.keys() {
                if own.is_some_and(|own| own.contains_key(field)) {
                    continue;
                }
                // The instance shows what the nested component has.
                let Some(value) = self.component_field(&own_ref.target, key, field)? else {
                    return Ok(false);
                };
                resets.entry(key).or_default().insert(field.clone(), value);
            }
        }
        let mut forwarded = Vec::new();
        for (key, entry) in new {
            let before = old.get(key).filter(|_| same);
            if before == Some(entry) {
                continue;
            }
            let Some(entry) = entry.as_object() else {
                return Ok(false);
            };
            let mut fields = match before.and_then(Value::as_object) {
                Some(before) => own_patch(before, entry),
                None => entry.clone(),
            };
            if fields.contains_key("props") {
                let props = props_over(
                    &empty_map(before.and_then(|before| before.get("props"))),
                    &empty_map(entry.get("props")),
                );
                fields.insert("props".into(), Value::Object(props));
            }
            fields.extend(resets.remove(key.as_str()).unwrap_or_default());
            forwarded.push((format!("{}/{key}", master.id_str()), fields));
        }
        for (key, fields) in resets {
            forwarded.push((format!("{}/{key}", master.id_str()), fields));
        }
        if holds_image(&patch) || forwarded.iter().any(|(_, fields)| holds_image(fields)) {
            return Err(Flat::Image);
        }
        self.patches.push((master.id_str().to_string(), patch));
        self.patches.extend(forwarded);
        Ok(true)
    }

    /// What `field` of the layer `layer` is in the component `target`, `null`
    /// when it has none. `None` for a layer inside a further instance and for
    /// property values, which have no such default.
    fn component_field(
        &self,
        target: &str,
        layer: &str,
        field: &str,
    ) -> Result<Option<Value>, Flat> {
        let master = self
            .links
            .component_by_id(target)
            .and_then(|component| self.masters.get(&component));
        let Some(master) = master.filter(|_| field != "props") else {
            return Ok(None);
        };
        let node = if layer == target {
            Some(&master.frame)
        } else {
            master.shallow.get(layer).or_else(|| {
                let layers = master.children.iter();
                layers.filter_map(|n| find_in_subtree(n, layer)).next()
            })
        };
        let Some(node) = node else { return Ok(None) };
        // A nested instance's look is not on the instance itself.
        if matches!(node, PenNode::Ref(_)) && !is_direct(field) && field != "variant" {
            return Ok(None);
        }
        let absent = if field == "visible" {
            Value::Bool(true)
        } else {
            Value::Null
        };
        let fields = match layer == target {
            true => Rc::new(json(node)?),
            false => master.json(layer, node)?,
        };
        Ok(Some(fields.get(field).cloned().unwrap_or(absent)))
    }

    fn see_shown(&mut self, master: &PenNode, own: &PenNode) {
        let (links, masters) = (self.links, self.masters);
        self.see(master, |field| shown_value(own, field, links, masters));
        // Styled text shows a string the property alone would not style.
        if let PenNode::Text(text) = own {
            let content = serde_json::to_value(&text.content).ok();
            for seen in self.seen.iter_mut().rev() {
                if seen.layer != master.id_str() {
                    break;
                }
                if let (BindingField::Content, Some(content)) = (&seen.field, &content) {
                    seen.raw = content.clone();
                    debug_assert_eq!(seen.value, Value::from(plain_text(&text.content)));
                }
            }
        }
    }

    /// Note what the bound fields of the master's layer show.
    fn see(&mut self, master: &PenNode, value: impl Fn(&BindingField) -> Option<Value>) {
        let Some(driven) = self.master.driven.get(master.id_str()) else {
            return;
        };
        for (property, field) in driven {
            if let Some(value) = value(field) {
                self.seen.push(Seen {
                    property: *property,
                    layer: master.id_str().to_string(),
                    field: field.clone(),
                    raw: value.clone(),
                    value,
                });
            }
        }
    }
}

fn is_direct(key: &str) -> bool {
    INSTANCE_DIRECT_PROPS.contains(&key)
}

/// The property value an assignment stands for, `None` for a component that
/// was not imported.
fn assigned_json(assigned: &Assigned, links: &ComponentLinks) -> Option<Value> {
    Some(match assigned {
        Assigned::Text(text) => Value::from(text.as_str()),
        Assigned::Boolean(value) => Value::from(*value),
        Assigned::Component(guid) => {
            let index = links.by_guid.get(guid)?;
            let id = links.components[*index].id.as_str();
            links.is_master(id).then(|| Value::from(id))?
        }
    })
}

/// Whether the shown value is the assigned one; Figma applies the layer's
/// text case on top of the property.
fn same_value(assigned: &Value, shown: &Value) -> bool {
    match (assigned.as_str(), shown.as_str()) {
        (Some(assigned), Some(shown)) => {
            assigned == shown || assigned.to_lowercase() == shown.to_lowercase()
        }
        _ => assigned == shown,
    }
}

fn move_into_props(
    source: &InstanceSource,
    master: &Master,
    links: &ComponentLinks,
    seen: Vec<Seen>,
    descendants: &mut BTreeMap<String, Patch>,
    report: &mut Report,
) -> Patch {
    let mut shown: Vec<Vec<Seen>> = master.properties.iter().map(|_| Vec::new()).collect();
    for seen in seen {
        shown[seen.property].push(seen);
    }
    let mut props = Patch::new();
    for (property, shown) in master.properties.iter().zip(shown) {
        let assigned = source
            .assigned
            .iter()
            .find(|(def, _)| *def == property.def)
            .map(|(_, value)| value);
        let wanted = assigned.and_then(|value| assigned_json(value, links));
        let is_wanted = |value: &Value| {
            wanted
                .as_ref()
                .is_some_and(|wanted| same_value(wanted, value))
        };
        // Layers of one property may show different values when the file
        // overrides one directly; the assigned one is the property's.
        let value = shown
            .iter()
            .find(|seen| is_wanted(&seen.value))
            .or(shown.first())
            .map(|seen| seen.value.clone())
            // Without a layer the value cannot change the look.
            .or_else(|| wanted.clone().filter(|_| property.bind.is_empty()));
        if let Some(assigned) = assigned {
            if !value.as_ref().is_some_and(is_wanted) {
                report.add(Row::ValueNotShown {
                    component: links.components[source.component].name.clone(),
                    property: property.name.clone(),
                    value: describe(assigned, links),
                });
            }
        }
        let Some(value) = value else { continue };
        if property.default.as_ref() == Some(&value) && !is_wanted(&value) {
            continue;
        }
        for seen in shown {
            let patch = descendants.entry(seen.layer).or_default();
            let covered = seen.raw == value;
            let (fields, key) = match &seen.field {
                BindingField::Prop(name) => {
                    let props = patch
                        .entry("props")
                        .or_insert_with(|| Value::Object(Patch::new()));
                    match props {
                        Value::Object(props) => (props, name.clone()),
                        _ => continue,
                    }
                }
                field => (&mut *patch, field.to_wire()),
            };
            if covered {
                fields.remove(&key);
                if seen.field == BindingField::Ref {
                    // It belongs to the component the property picks.
                    fields.remove("variant");
                }
            } else {
                fields.insert(key, seen.raw);
            }
            if patch
                .get("props")
                .and_then(Value::as_object)
                .is_some_and(Patch::is_empty)
            {
                patch.remove("props");
            }
        }
        props.insert(property.name.clone(), value);
    }
    props
}

fn describe(assigned: &Assigned, links: &ComponentLinks) -> String {
    const SHOWN_CHARS: usize = 40;
    match assigned {
        Assigned::Text(text) if text.chars().count() > SHOWN_CHARS => {
            format!(
                "\"{}…\"",
                text.chars().take(SHOWN_CHARS).collect::<String>()
            )
        }
        Assigned::Text(text) => format!("\"{text}\""),
        Assigned::Boolean(value) => value.to_string(),
        Assigned::Component(guid) => match links.by_guid.get(guid) {
            Some(index) => format!("\"{}\"", links.components[*index].name),
            None => "a component that was not imported".to_string(),
        },
    }
}
