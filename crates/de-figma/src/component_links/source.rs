//! The component properties, their bindings and the variant sets a decoded
//! file declares.
//!
//! The bindings (`componentPropRefs`) and values (`componentPropAssignments`)
//! have known field names. The definition records do not appear in any file
//! this importer has been checked against, so they are recognised by shape:
//! an entry of a `componentProp…` array that has a name and its own guid. A
//! property whose definition is not found is named after the layer it drives.

use super::report::{Report, Row};
use super::ComponentLinks;
use crate::component_props::{assignment_entries, assignment_target, visit_references};
use crate::figma_types::FigGuid;
use crate::kiwi::FigValue;
use crate::tree::TreeNode;
use de_editor_core::component_set::parse_variant_name;
use jian_ops_schema::component_props::ComponentPropertyType;
use jian_ops_schema::component_set::VariantValues;
use std::collections::{HashMap, HashSet};

const REFERENCE_KEYS: [&str; 2] = ["componentPropRefs", "componentPropertyReferences"];
const ASSIGNMENTS_KEY: &str = "componentPropAssignments";
/// How far a chain of definitions standing for each other is followed.
const MAX_ALIAS_HOPS: usize = 8;

/// The layer field a property drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SourceField {
    Content,
    Visible,
    Component,
    /// A property of a nested instance, by its definition.
    Nested(FigGuid),
}

impl SourceField {
    fn kind(self) -> Option<ComponentPropertyType> {
        match self {
            Self::Content => Some(ComponentPropertyType::Text),
            Self::Visible => Some(ComponentPropertyType::Boolean),
            Self::Component => Some(ComponentPropertyType::Instance),
            Self::Nested(_) => None,
        }
    }
}

/// One property of a component.
#[derive(Debug, Clone)]
pub(super) struct SourceProperty {
    pub name: String,
    pub def: FigGuid,
    /// The type, when a binding anywhere in the variant set gives it.
    pub kind: Option<ComponentPropertyType>,
    pub bindings: Vec<(FigGuid, SourceField)>,
    pub preferred: Vec<String>,
}

/// One component on the imported pages.
#[derive(Debug, Clone)]
pub(super) struct Component {
    pub id: String,
    pub name: String,
    pub properties: Vec<SourceProperty>,
    pub variant: Option<VariantValues>,
}

impl Component {
    pub fn is_linkable(&self) -> bool {
        !self.properties.is_empty() || self.variant.is_some()
    }
}

/// A variant set: its axes in order, and its members, the default first.
#[derive(Debug, Clone, Default)]
pub(super) struct SetSource {
    pub axes: Vec<String>,
    pub members: Vec<usize>,
}

/// A property value an instance sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Assigned {
    Text(String),
    Boolean(bool),
    Component(FigGuid),
}

/// A property definition record.
#[derive(Debug, Default)]
struct Definition {
    name: Option<String>,
    /// Strings nested in the record; component keys among them are the
    /// preferred values.
    strings: Vec<String>,
    /// Entries of the lists nested in the record.
    listed: usize,
}

type Binding = (FigGuid, FigGuid, SourceField, String);

#[derive(Default)]
struct Reader<'t> {
    components: Vec<Component>,
    by_guid: HashMap<FigGuid, usize>,
    definitions: HashMap<FigGuid, Definition>,
    aliases: HashMap<FigGuid, FigGuid>,
    /// Definitions listed on a component or its set, in order.
    declared: HashMap<FigGuid, Vec<FigGuid>>,
    /// `(definition, layer, field, layer name)` per component.
    bindings: Vec<Vec<Binding>>,
    /// Component → the set it is a variant of.
    set_of: HashMap<usize, FigGuid>,
    sets: HashMap<FigGuid, SetSource>,
    /// Published key → component id.
    keys: HashMap<&'t str, String>,
    /// Whether any instance sets a property.
    has_values: bool,
    report: Report,
}

pub(super) fn read(
    pages: &[&TreeNode],
    component_map: &HashMap<String, String>,
) -> Option<ComponentLinks> {
    let mut reader = Reader::default();
    for page in pages {
        reader.walk(page, None, component_map);
    }
    reader.name_properties();
    let Reader {
        components,
        by_guid,
        aliases,
        sets,
        report,
        has_values,
        ..
    } = reader;
    // Values of components that are not here still have to be reported.
    if !has_values && report.is_empty() && !components.iter().any(Component::is_linkable) {
        return None;
    }
    let mut swap_layers = HashSet::new();
    let mut toggled_layers = HashSet::new();
    for property in components.iter().flat_map(|c| &c.properties) {
        for (layer, field) in &property.bindings {
            match field {
                SourceField::Component => swap_layers.insert(*layer),
                SourceField::Visible => toggled_layers.insert(*layer),
                SourceField::Content | SourceField::Nested(_) => false,
            };
        }
    }
    let by_id = components
        .iter()
        .enumerate()
        .map(|(index, component)| (component.id.clone(), index))
        .collect();
    Some(ComponentLinks {
        components,
        by_id,
        found: HashSet::new(),
        by_guid,
        sets,
        aliases,
        swap_layers,
        toggled_layers,
        origins: Vec::new(),
        instances: HashMap::new(),
        kept_hidden: HashSet::new(),
        owners: Vec::new(),
        expanding: 0,
        report,
    })
}

fn guid_of(figma: &FigValue) -> Option<FigGuid> {
    figma.get("guid").and_then(FigGuid::from_value)
}

/// Whether an instance sets property values, on itself or further in.
fn sets_values(figma: &FigValue) -> bool {
    let data = figma.get("symbolData");
    let holds = |holder: &FigValue| {
        holder
            .get_array(ASSIGNMENTS_KEY)
            .is_some_and(|values| !values.is_empty())
    };
    figma.get_str("type") == Some("INSTANCE")
        && (holds(figma)
            || data.is_some_and(holds)
            || data
                .and_then(|data| data.get_array("symbolOverrides"))
                .is_some_and(|entries| entries.iter().any(holds)))
}

fn is_shown(figma: &FigValue) -> bool {
    figma.get_bool("visible") != Some(false) && figma.get_f64("opacity").is_none_or(|o| o > 0.0)
}

/// The definition `def` stands for: a variant's own definition points at the
/// one its set declares.
pub(super) fn canonical(aliases: &HashMap<FigGuid, FigGuid>, def: FigGuid) -> FigGuid {
    let mut current = def;
    for _ in 0..MAX_ALIAS_HOPS {
        match aliases.get(&current) {
            Some(next) => current = *next,
            None => break,
        }
    }
    current
}

/// The layer field a reference drives. Figma spells the field in upper snake
/// case (`OVERRIDDEN_SYMBOL_ID` is the layer's `overriddenSymbolID`).
fn reference_field(reference: &FigValue) -> Option<SourceField> {
    let raw = reference
        .get_str("componentPropNodeField")
        .or_else(|| reference.get_str("type"))?;
    match raw.replace('_', "").to_ascii_lowercase().as_str() {
        "textdata" => Some(SourceField::Content),
        "visible" => Some(SourceField::Visible),
        "overriddensymbolid" | "instanceswap" => Some(SourceField::Component),
        _ => None,
    }
}

/// Every guid inside `value`.
fn visit_guids(value: &FigValue, visit: &mut impl FnMut(FigGuid)) {
    match value {
        FigValue::Array(items) => items.iter().for_each(|item| visit_guids(item, visit)),
        FigValue::Object(pairs) => {
            if let Some(guid) = FigGuid::from_value(value) {
                visit(guid);
            }
            for (_, item) in pairs {
                visit_guids(item, visit);
            }
        }
        _ => {}
    }
}

fn nested_strings(value: &FigValue, out: &mut Definition) {
    match value {
        FigValue::Str(text) => out.strings.push(text.clone()),
        FigValue::Array(items) => {
            out.listed += items.len();
            items.iter().for_each(|item| nested_strings(item, out));
        }
        FigValue::Object(pairs) => pairs.iter().for_each(|(_, item)| nested_strings(item, out)),
        _ => {}
    }
}

/// The first boolean directly inside a value record.
fn boolean_in(value: &FigValue) -> Option<bool> {
    let FigValue::Object(pairs) = value else {
        return None;
    };
    pairs.iter().find_map(|(_, item)| item.as_bool())
}

fn assigned_value(assignment: &FigValue) -> Option<Assigned> {
    let direct = assignment.get("value");
    let variable = assignment.get("varValue").and_then(|v| v.get("value"));
    let text = direct
        .and_then(|value| value.get("textValue"))
        .or_else(|| variable.and_then(|value| value.get("textDataValue")))
        .and_then(|text| text.get_str("characters"));
    if let Some(text) = text {
        return Some(Assigned::Text(text.to_string()));
    }
    if let Some(guid) = assignment_target(assignment) {
        return FigGuid::from_value(&guid).map(Assigned::Component);
    }
    direct
        .and_then(boolean_in)
        .or_else(|| variable.and_then(boolean_in))
        .map(Assigned::Boolean)
}

/// The property values an instance sets, the last value of each definition.
pub(super) fn assigned_values(
    figma: &FigValue,
    aliases: &HashMap<FigGuid, FigGuid>,
) -> Vec<(FigGuid, Assigned)> {
    let own = assignment_entries(figma);
    let outer = figma.get_array(super::ASSIGNED_KEY).unwrap_or_default();
    let mut out: Vec<(FigGuid, Assigned)> = Vec::new();
    for assignment in own.iter().chain(outer) {
        let Some(def) = assignment.get("defID").and_then(FigGuid::from_value) else {
            continue;
        };
        let Some(value) = assigned_value(assignment) else {
            continue;
        };
        let def = canonical(aliases, def);
        match out.iter_mut().find(|(known, _)| *known == def) {
            Some(entry) => entry.1 = value,
            None => out.push((def, value)),
        }
    }
    out
}

/// A property name the editor accepts: no `#12:3` suffix, no `.` or `/`.
pub(super) fn property_name(raw: &str) -> Option<String> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let base = match raw.rsplit_once('#') {
        Some((base, suffix))
            if suffix
                .split_once(':')
                .is_some_and(|(session, local)| digits(session) && digits(local)) =>
        {
            base
        }
        _ => raw,
    };
    let name = base.replace(['.', '/'], "-");
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// `name`, or `name 2`, `name 3`, … when it is taken.
fn unique_name(name: &str, used: &mut HashSet<String>) -> String {
    let mut candidate = name.to_string();
    let mut count = 2;
    while !used.insert(candidate.clone()) {
        candidate = format!("{name} {count}");
        count += 1;
    }
    candidate
}

impl<'t> Reader<'t> {
    fn walk(&mut self, node: &'t TreeNode, owner: Option<usize>, ids: &HashMap<String, String>) {
        let figma = &node.figma;
        let guid = guid_of(figma);
        self.read_definitions(figma, guid);
        self.has_values |= sets_values(figma);
        let mut owner = owner;
        if figma.get_str("type") == Some("SYMBOL") {
            if let Some((guid, id)) =
                guid.and_then(|guid| Some((guid, ids.get(&guid.to_key())?.clone())))
            {
                owner = Some(self.components.len());
                self.by_guid.insert(guid, self.components.len());
                if let Some(key) = figma.get_str("componentKey").filter(|key| !key.is_empty()) {
                    self.keys.insert(key, id.clone());
                }
                self.components.push(Component {
                    id,
                    name: figma.get_str("name").unwrap_or("").to_string(),
                    properties: Vec::new(),
                    variant: None,
                });
                self.bindings.push(Vec::new());
            }
        }
        if let (Some(owner), Some(guid)) = (owner, guid) {
            self.read_bindings(figma, guid, owner);
        }
        for child in &node.children {
            self.walk(child, owner, ids);
        }
        if let Some(guid) = guid.filter(|_| owner.is_none()) {
            self.read_set(node, guid);
        }
    }

    fn read_definitions(&mut self, figma: &FigValue, holder: Option<FigGuid>) {
        let (FigValue::Object(pairs), Some(holder)) = (figma, holder) else {
            return;
        };
        for (key, value) in pairs {
            let key = key.as_ref();
            if !key.starts_with("componentProp")
                || key == ASSIGNMENTS_KEY
                || REFERENCE_KEYS.contains(&key)
            {
                continue;
            }
            for entry in value.as_array().unwrap_or_default() {
                let FigValue::Object(fields) = entry else {
                    continue;
                };
                let mut guids = fields
                    .iter()
                    .filter_map(|(_, field)| FigGuid::from_value(field));
                let Some(def) = guids.next() else { continue };
                if let Some(parent) = guids.next().filter(|parent| *parent != def) {
                    self.aliases.insert(def, parent);
                }
                let mut definition = Definition {
                    name: entry.get_str("name").and_then(property_name),
                    ..Definition::default()
                };
                for (_, field) in fields {
                    if matches!(field, FigValue::Array(_) | FigValue::Object(_)) {
                        nested_strings(field, &mut definition);
                    }
                }
                self.definitions.insert(def, definition);
                self.declared.entry(holder).or_default().push(def);
            }
        }
    }

    fn read_bindings(&mut self, figma: &FigValue, layer: FigGuid, owner: usize) {
        let name = figma.get_str("name").unwrap_or("");
        for key in REFERENCE_KEYS {
            let Some(references) = figma.get(key) else {
                continue;
            };
            visit_references(references, &mut |reference| {
                let Some(def) = reference.get("defID").and_then(FigGuid::from_value) else {
                    return;
                };
                match reference_field(reference) {
                    Some(field) => {
                        self.bindings[owner].push((def, layer, field, name.to_string()));
                    }
                    None => self.report.add(Row::UnknownField {
                        component: self.components[owner].name.clone(),
                        layer: name.to_string(),
                    }),
                }
            });
        }
        if figma.get_str("type") != Some("INSTANCE") {
            return;
        }
        // A nested instance whose value names a definition instead of holding
        // a value takes it from its owner. Whether the guid is one is known
        // once every definition is read.
        for assignment in assignment_entries(figma) {
            let inner = assignment.get("defID").and_then(FigGuid::from_value);
            if let (Some(inner), Some(value)) = (inner, assignment.get("varValue")) {
                visit_guids(value, &mut |outer| {
                    let field = SourceField::Nested(inner);
                    self.bindings[owner].push((outer, layer, field, name.to_string()));
                });
            }
        }
    }

    /// A frame holding nothing but components named `axis=value, …` is a
    /// variant set.
    fn read_set(&mut self, node: &'t TreeNode, guid: FigGuid) {
        if node.children.is_empty() || node.figma.get_str("type") == Some("CANVAS") {
            return;
        }
        let mut members = Vec::new();
        for child in &node.children {
            let figma = &child.figma;
            let index = guid_of(figma).and_then(|guid| self.by_guid.get(&guid).copied());
            let pairs = figma.get_str("name").and_then(parse_variant_name);
            let (Some(index), Some(pairs)) = (index, pairs) else {
                return;
            };
            if figma.get_str("type") != Some("SYMBOL")
                || pairs.iter().any(|(_, value)| value.contains('='))
            {
                return;
            }
            let (x, y) = crate::common::extract_position(figma);
            members.push((is_shown(figma), y, x, index, pairs));
        }
        members.retain(|(shown, ..)| *shown);
        // Figma's default variant is the one at the top left.
        members.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)));
        let mut set = SetSource::default();
        for (_, _, _, index, pairs) in members {
            for (axis, _) in &pairs {
                if !set.axes.contains(axis) {
                    set.axes.push(axis.clone());
                }
            }
            set.members.push(index);
            self.set_of.insert(index, guid);
            self.components[index].variant = Some(pairs.into_iter().collect());
        }
        let Some(default) = set.members.first() else {
            return;
        };
        if let Some(key) = node
            .figma
            .get_str("componentKey")
            .filter(|key| !key.is_empty())
        {
            self.keys.insert(key, self.components[*default].id.clone());
        }
        // Variants share their set's name in messages.
        let name = node.figma.get_str("name").unwrap_or("");
        for index in &set.members {
            let component = &mut self.components[*index];
            component.name = format!("{name} ({})", component.name);
        }
        self.sets.insert(guid, set);
    }

    /// Give every definition one name per component, shared by the variants
    /// of a set, and attach the bindings.
    fn name_properties(&mut self) {
        let mut guids: Vec<Option<FigGuid>> = vec![None; self.components.len()];
        for (guid, index) in &self.by_guid {
            guids[*index] = Some(*guid);
        }
        let bindings = std::mem::take(&mut self.bindings);
        let mut done = vec![false; self.components.len()];
        for index in 0..self.components.len() {
            if done[index] {
                continue;
            }
            let set = self.set_of.get(&index).copied();
            let members = match set.and_then(|set| self.sets.get(&set)) {
                Some(source) => source.members.clone(),
                None => vec![index],
            };
            let holders = set
                .into_iter()
                .chain(members.iter().filter_map(|member| guids[*member]));
            let listed: Vec<FigGuid> = holders
                .filter_map(|holder| self.declared.get(&holder))
                .flatten()
                .copied()
                .collect();
            self.name_scope(&members, set, listed, &bindings);
            for member in members {
                done[member] = true;
            }
        }
    }

    fn name_scope(
        &mut self,
        members: &[usize],
        set: Option<FigGuid>,
        listed: Vec<FigGuid>,
        bindings: &[Vec<Binding>],
    ) {
        let mut order: Vec<FigGuid> = Vec::new();
        for def in listed {
            let def = canonical(&self.aliases, def);
            if !order.contains(&def) {
                order.push(def);
            }
        }
        // Definitions first; then what is only known from a binding. A nested
        // value's guid counts only when it names one of the definitions.
        let mut bound: HashMap<FigGuid, Vec<(usize, &Binding)>> = HashMap::new();
        for member in members {
            for binding in &bindings[*member] {
                let def = canonical(&self.aliases, binding.0);
                if !order.contains(&def) {
                    if matches!(binding.2, SourceField::Nested(_)) {
                        continue;
                    }
                    order.push(def);
                }
                bound.entry(def).or_default().push((*member, binding));
            }
        }
        let axes: Vec<String> = set
            .and_then(|set| self.sets.get(&set))
            .map(|set| set.axes.iter().filter_map(|a| property_name(a)).collect())
            .unwrap_or_default();
        let mut used = HashSet::new();
        for def in order {
            let uses = bound.remove(&def).unwrap_or_default();
            let definition = self.definitions.get(&def);
            let known = definition.and_then(|d| d.name.clone());
            let owner = &self.components[members[0]].name;
            if uses.is_empty() {
                // A variant axis is a definition no layer refers to.
                if let Some(name) = known.filter(|name| !axes.contains(name)) {
                    self.report.add(Row::NotBound {
                        component: owner.clone(),
                        property: name,
                    });
                }
                continue;
            }
            let name = known.unwrap_or_else(|| {
                let layer = uses.iter().find_map(|(_, b)| property_name(&b.3));
                let name = layer.unwrap_or_else(|| "Property".to_string());
                self.report.add(Row::NamedAfterLayer {
                    component: owner.clone(),
                    property: name.clone(),
                });
                name
            });
            let name = unique_name(&name, &mut used);
            let kind = uses.iter().find_map(|(_, binding)| binding.2.kind());
            let mut preferred = Vec::new();
            if let (Some(definition), Some(ComponentPropertyType::Instance)) = (definition, &kind) {
                for id in definition
                    .strings
                    .iter()
                    .filter_map(|key| self.keys.get(key.as_str()))
                {
                    if !preferred.contains(id) {
                        preferred.push(id.clone());
                    }
                }
                let missing = definition.listed.saturating_sub(preferred.len());
                if missing > 0 {
                    self.report.add_many(
                        Row::PreferredNotImported {
                            component: owner.clone(),
                            property: name.clone(),
                        },
                        missing,
                    );
                }
            }
            for member in members {
                let bindings = uses
                    .iter()
                    .filter(|(owner, _)| owner == member)
                    .map(|(_, binding)| (binding.1, binding.2))
                    .collect();
                self.components[*member].properties.push(SourceProperty {
                    name: name.clone(),
                    def,
                    kind: kind.clone(),
                    bindings,
                    preferred: preferred.clone(),
                });
            }
        }
    }
}
