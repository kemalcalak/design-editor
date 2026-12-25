//! Text and boolean property values an instance sets, shown on the layers
//! the properties drive.
//!
//! A file may hold such a value only as a `componentPropAssignments` entry on
//! the instance, or on an override of a nested one. This pass finds the
//! layers of the instance's component the property drives and writes the
//! value down per layer path under [`VALUES_KEY`], next to the overrides the
//! file holds itself. It is a list of its own because the override resolution
//! guesses layers from the number and order of the file's own entries; these
//! are exact. An override of the same field on the layer wins over a value.

use crate::component_schema::{
    assigned_definition, assignments, boolean_value, definitions, outer_definition, references,
    text_value, Definitions, NodeField,
};
use crate::figma_types::FigGuid;
use crate::kiwi::FigValue;
use crate::tree::guid_to_string;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

/// The property values of an instance: override entries holding one
/// `textData` or `visible`.
pub(crate) const VALUES_KEY: &str = "__propertyValues";

/// How deep a value is handed on to instances inside instances.
const MAX_NESTING: usize = 8;
/// How far a layer is from its component at most.
const MAX_DEPTH: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Text,
    Visible,
    /// A property of a nested instance, by its definition.
    Nested(FigGuid),
}

/// A layer a property drives.
struct Target {
    component: FigGuid,
    layer: FigGuid,
    field: Field,
}

#[derive(Default)]
struct Properties {
    definitions: Definitions,
    /// The value a definition starts with, as an assignment.
    initial: HashMap<FigGuid, FigValue>,
    targets: HashMap<FigGuid, Vec<Target>>,
    /// Instance → the component it shows.
    shows: HashMap<FigGuid, FigGuid>,
}

/// The value of every layer path and field, in the order they were found.
#[derive(Default)]
struct Values {
    entries: Vec<(Vec<FigGuid>, &'static str, FigValue)>,
    places: HashMap<(Vec<FigGuid>, &'static str), usize>,
}

impl Values {
    /// A later value of a path and field replaces the one before.
    fn set(&mut self, path: Vec<FigGuid>, key: &'static str, value: FigValue) {
        match self.places.entry((path, key)) {
            Entry::Occupied(place) => self.entries[*place.get()].2 = value,
            Entry::Vacant(place) => {
                self.entries.push((place.key().0.clone(), key, value));
                place.insert(self.entries.len() - 1);
            }
        }
    }
}

/// Finds the component a layer path shows.
type ComponentAt<'a> = dyn Fn(&[FigGuid]) -> Option<FigGuid> + 'a;

fn guid_of(value: &FigValue, field: &str) -> Option<FigGuid> {
    value.get(field).and_then(FigGuid::from_value)
}

fn shown_component(instance: &FigValue) -> Option<FigGuid> {
    guid_of(instance, "overriddenSymbolID")
        .or_else(|| guid_of(instance.get("symbolData")?, "symbolID"))
}

fn path_of(entry: &FigValue) -> Option<Vec<FigGuid>> {
    let guids = entry.get("guidPath")?.get_array("guids")?;
    guids.iter().map(FigGuid::from_value).collect()
}

fn overrides_of(instance: &FigValue) -> &[FigValue] {
    instance
        .get("symbolData")
        .and_then(|data| data.get_array("symbolOverrides"))
        .unwrap_or_default()
}

impl Properties {
    fn read(nodes: &[FigValue]) -> Self {
        let mut out = Self {
            definitions: Definitions::read(nodes),
            ..Self::default()
        };
        // Layers with something to drive, before their component is known.
        let mut driven: Vec<(FigGuid, FigGuid, Field)> = Vec::new();
        for node in nodes {
            for definition in definitions(node) {
                if let Some(initial) = definition.initial() {
                    out.initial.insert(definition.id, initial);
                }
            }
            let Some(layer) = guid_of(node, "guid") else {
                continue;
            };
            for reference in references(node) {
                let field = match out.definitions.field(&reference) {
                    NodeField::Text => Field::Text,
                    NodeField::Visible => Field::Visible,
                    NodeField::Component | NodeField::Unsupported => continue,
                };
                driven.push((reference.def, layer, field));
            }
            if node.get_str("type") == Some("INSTANCE") {
                if let Some(component) = shown_component(node) {
                    out.shows.insert(layer, component);
                }
                for assignment in assignments(node) {
                    let defs = assigned_definition(assignment).zip(outer_definition(assignment));
                    if let Some((inner, outer)) = defs {
                        driven.push((outer, layer, Field::Nested(inner)));
                    }
                }
            }
        }
        if driven
            .iter()
            .all(|(_, _, field)| matches!(field, Field::Nested(_)))
        {
            return out;
        }
        let places: HashMap<FigGuid, (Option<FigGuid>, bool)> = nodes
            .iter()
            .filter_map(|node| {
                let parent = node.get("parentIndex").and_then(|p| guid_of(p, "guid"));
                let is_component = node.get_str("type") == Some("SYMBOL");
                Some((guid_of(node, "guid")?, (parent, is_component)))
            })
            .collect();
        for (def, layer, field) in driven {
            let mut place = Some(layer);
            for _ in 0..MAX_DEPTH {
                let Some((guid, (parent, is_component))) =
                    place.and_then(|guid| Some((guid, *places.get(&guid)?)))
                else {
                    break;
                };
                if is_component && !out.definitions.is_deleted(def) {
                    out.targets
                        .entry(out.definitions.canonical(def))
                        .or_default()
                        .push(Target {
                            component: guid,
                            layer,
                            field,
                        });
                }
                if is_component {
                    break;
                }
                place = parent;
            }
        }
        out
    }

    /// What `assignment` sets, looked up in `outer` (the assignments of the
    /// surrounding instance) or the outer definition when it names one.
    fn resolved<'a>(
        &'a self,
        assignment: &'a FigValue,
        outer: &'a [FigValue],
    ) -> Option<&'a FigValue> {
        let Some(def) = outer_definition(assignment) else {
            return Some(assignment);
        };
        if self.definitions.is_deleted(def) {
            return None;
        }
        let canonical = |def| self.definitions.canonical(def);
        let def = canonical(def);
        let set = outer
            .iter()
            .rev()
            .find(|assignment| assigned_definition(assignment).map(canonical) == Some(def));
        set.filter(|assignment| outer_definition(assignment).is_none())
            .or_else(|| self.initial.get(&def))
    }

    fn values_of(&self, instance: &FigValue) -> Values {
        let own = assignments(instance);
        let entries = overrides_of(instance);
        let swapped: HashMap<Vec<FigGuid>, FigGuid> = entries
            .iter()
            .filter_map(|entry| Some((path_of(entry)?, guid_of(entry, "overriddenSymbolID")?)))
            .collect();
        // A path may show another component than the file's own instance.
        let component_at = |path: &[FigGuid]| {
            let shown = || self.shows.get(path.last()?);
            swapped.get(path).or_else(shown).copied()
        };
        let mut route = Route {
            properties: self,
            component_at: &component_at,
            path: Vec::new(),
            open: Vec::new(),
            values: Values::default(),
        };
        for assignment in own {
            if let Some(value) = self.resolved(assignment, &[]) {
                let def = assigned_definition(assignment);
                route.follow(shown_component(instance), def, value);
            }
        }
        for entry in entries {
            let set = assignments(entry);
            let Some(path) = path_of(entry).filter(|path| !set.is_empty() && !path.is_empty())
            else {
                continue;
            };
            let outer = if path.len() == 1 { own } else { &[] };
            let component = component_at(&path);
            route.path = path;
            for assignment in set {
                if let Some(value) = self.resolved(assignment, outer) {
                    route.follow(component, assigned_definition(assignment), value);
                }
            }
        }
        route.values
    }
}

/// Follows a value from an instance to the layers it is shown on.
struct Route<'a> {
    properties: &'a Properties,
    component_at: &'a ComponentAt<'a>,
    /// Where the value has got to, and the components on the way.
    path: Vec<FigGuid>,
    open: Vec<FigGuid>,
    values: Values,
}

impl Route<'_> {
    /// Write `value` of the property `def` down for every layer of
    /// `component` it drives. An unknown component takes every layer: a path
    /// that is not in the instance finds nothing to change. A component that
    /// hands a property on to instances of itself is entered once; following
    /// all of them would take a number of steps no file is worth.
    fn follow(&mut self, component: Option<FigGuid>, def: Option<FigGuid>, value: &FigValue) {
        let properties = self.properties;
        let definitions = &properties.definitions;
        let Some(def) = def.filter(|def| !definitions.is_deleted(*def)) else {
            return;
        };
        let targets = properties.targets.get(&definitions.canonical(def));
        for target in targets.into_iter().flatten() {
            if component.is_some_and(|component| component != target.component)
                || self.open.contains(&target.component)
            {
                continue;
            }
            self.path.push(target.layer);
            let shown = match target.field {
                Field::Text => text_value(value).map(|text| ("textData", text)),
                Field::Visible => boolean_value(value).map(|on| ("visible", FigValue::Bool(on))),
                Field::Nested(inner) => {
                    if self.path.len() < MAX_NESTING {
                        self.open.push(target.component);
                        self.follow((self.component_at)(&self.path), Some(inner), value);
                        self.open.pop();
                    }
                    None
                }
            };
            if let Some((key, value)) = shown {
                self.values.set(self.path.clone(), key, value);
            }
            self.path.pop();
        }
    }
}

fn entry(path: Vec<FigGuid>, key: &str, value: FigValue) -> FigValue {
    let guids = path
        .into_iter()
        .map(|guid| {
            FigValue::Object(vec![
                ("sessionID".into(), FigValue::Uint(guid.session_id)),
                ("localID".into(), FigValue::Uint(guid.local_id)),
            ])
        })
        .collect();
    FigValue::Object(vec![
        (VALUES_KEY.into(), FigValue::Bool(true)),
        (
            "guidPath".into(),
            FigValue::Object(vec![("guids".into(), FigValue::Array(guids))]),
        ),
        (key.into(), value),
    ])
}

/// Write the text and boolean values every instance sets under
/// [`VALUES_KEY`]. Component swaps have to be resolved already.
pub(crate) fn resolve_property_values(nodes: &mut [FigValue]) {
    let properties = Properties::read(nodes);
    if properties.targets.is_empty() {
        return;
    }
    for node in nodes {
        if node.get_str("type") != Some("INSTANCE") {
            continue;
        }
        let values = properties.values_of(node).entries;
        if !values.is_empty() {
            let entries = values.into_iter().map(|(path, key, v)| entry(path, key, v));
            let entries = entries.collect();
            node.set(VALUES_KEY, FigValue::Array(entries));
        }
    }
}

/// Every override of an instance: the file's own, then its property values.
pub(crate) fn instance_overrides(instance: &FigValue) -> Option<Vec<FigValue>> {
    let own = instance
        .get("symbolData")
        .and_then(|data| data.get_array("symbolOverrides"));
    let values = instance.get_array(VALUES_KEY);
    match (own, values) {
        (None, None) => None,
        _ => Some([own.unwrap_or_default(), values.unwrap_or_default()].concat()),
    }
}

/// The file's own overrides and the property values of
/// [`instance_overrides`].
pub(crate) fn split_values(overrides: &[FigValue]) -> (&[FigValue], &[FigValue]) {
    let is_value = |entry: &FigValue| entry.get(VALUES_KEY).is_some();
    let own = overrides.iter().position(is_value);
    overrides.split_at(own.unwrap_or(overrides.len()))
}

/// Add property values to the resolved overrides of an instance's layers.
/// Values for layers inside a nested instance go to that instance.
pub(crate) fn add_values(
    values: &[FigValue],
    layers: &HashSet<String>,
    heads: &HashMap<String, String>,
    overrides: &mut HashMap<String, FigValue>,
) {
    for value in values {
        let guids = value.get("guidPath").and_then(|p| p.get_array("guids"));
        let Some((head, rest)) = guids.and_then(<[FigValue]>::split_first) else {
            continue;
        };
        let Some(head) = guid_to_string(head) else {
            continue;
        };
        let layer = if layers.contains(&head) {
            &head
        } else {
            match heads.get(&head) {
                Some(layer) => layer,
                None => continue,
            }
        };
        let known = overrides
            .entry(layer.clone())
            .or_insert_with(|| FigValue::Object(Vec::new()));
        if rest.is_empty() {
            for key in ["textData", "visible"] {
                if let (Some(value), None) = (value.get(key), known.get(key)) {
                    known.set(key, value.clone());
                }
            }
            continue;
        }
        let mut inner = value.clone();
        let path = FigValue::Object(vec![("guids".into(), FigValue::Array(rest.to_vec()))]);
        inner.set("guidPath", path);
        match known.get_array_mut(VALUES_KEY) {
            Some(values) => values.push(inner),
            None => known.set(VALUES_KEY, FigValue::Array(vec![inner])),
        }
    }
}

fn same_field(a: &FigValue, b: &FigValue) -> Option<&'static str> {
    let key = ["textData", "visible"]
        .into_iter()
        .find(|key| a.get(key).is_some() && b.get(key).is_some())?;
    (path_of(a)? == path_of(b)?).then_some(key)
}

/// Hand the values an outer instance sets to the nested instance `figma`,
/// over its own values and its own overrides (`own`).
pub(crate) fn take_outer_values(figma: &mut FigValue, own: &mut [FigValue], outer: &[FigValue]) {
    let mut values = figma.get_array(VALUES_KEY).unwrap_or_default().to_vec();
    values.retain(|value| !outer.iter().any(|new| same_field(value, new).is_some()));
    values.extend(outer.iter().cloned());
    figma.set(VALUES_KEY, FigValue::Array(values));
    for entry in own {
        for new in outer {
            if let (Some(key), FigValue::Object(fields)) = (same_field(entry, new), &mut *entry) {
                fields.retain(|(name, _)| name.as_ref() != key);
            }
        }
    }
}

/// Whether a text value in `values` belongs to another layer than `entry`
/// overrides. Only paths of one session can be told apart; other ones may be
/// an instance's private numbering of the same layer.
pub(crate) fn drives_other_text(values: &[FigValue], entry: &FigValue) -> bool {
    let Some(path) = path_of(entry) else {
        return false;
    };
    let mut texts = values
        .iter()
        .filter(|value| value.get("textData").is_some());
    texts.any(|value| {
        path_of(value).is_some_and(|driven| {
            driven != path
                && driven.first().map(|guid| guid.session_id)
                    == path.first().map(|guid| guid.session_id)
        })
    })
}
