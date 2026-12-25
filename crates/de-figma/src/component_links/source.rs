//! The component properties, their bindings and the variant sets a decoded
//! file declares (see `component_schema` for the records). A property whose
//! definition is not in the file is named after the layer it drives.

use super::report::{Report, Row};
use super::ComponentLinks;
use crate::component_props::assignment_target;
use crate::component_schema::{
    assigned_definition, assignments, boolean_value, canonical, definitions, outer_definition,
    references, text_value, NodeField, PropType,
};
use crate::figma_types::FigGuid;
use crate::kiwi::FigValue;
use crate::layout_positioning::is_in_flow;
use crate::tree::TreeNode;
use de_editor_core::component_set::parse_variant_name;
use jian_ops_schema::component_props::ComponentPropertyType;
use jian_ops_schema::component_set::VariantValues;
use std::collections::{HashMap, HashSet};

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
    /// The values of an axis in the order the file lists them.
    pub orders: HashMap<String, Vec<String>>,
}

/// A property value an instance sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Assigned {
    Text(String),
    Boolean(bool),
    Component(FigGuid),
}

/// What the file says about a property.
#[derive(Debug, Default)]
struct Declaration {
    /// The name as Figma shows it; axis names are used as they are.
    raw_name: Option<String>,
    kind: Option<PropType>,
    /// Component keys offered for a swap.
    preferred: Vec<String>,
}

/// One layer a property drives.
#[derive(Debug, Clone)]
struct Binding {
    def: FigGuid,
    layer: FigGuid,
    field: SourceField,
    /// The property's name when its definition is not in the file.
    fallback_name: String,
}

#[derive(Default)]
struct Reader<'t> {
    components: Vec<Component>,
    by_guid: HashMap<FigGuid, usize>,
    declarations: HashMap<FigGuid, Declaration>,
    aliases: HashMap<FigGuid, FigGuid>,
    deleted: HashSet<FigGuid>,
    /// Definitions listed on a component or its set, in order.
    declared: HashMap<FigGuid, Vec<FigGuid>>,
    /// Per component.
    bindings: Vec<Vec<Binding>>,
    /// Component → the set it is a variant of.
    set_of: HashMap<usize, FigGuid>,
    sets: HashMap<FigGuid, SetSource>,
    /// Published key → component id.
    keys: HashMap<&'t str, String>,
    /// Layers in the flow of an auto-layout parent.
    in_flow: HashSet<FigGuid>,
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
        reader.walk(page, None, None, component_map);
    }
    reader.name_properties();
    let Reader {
        components,
        by_guid,
        aliases,
        sets,
        report,
        has_values,
        in_flow,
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
        in_flow,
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
    figma.get_str("type") == Some("INSTANCE")
        && (!assignments(figma).is_empty()
            || figma
                .get("symbolData")
                .and_then(|data| data.get_array("symbolOverrides"))
                .is_some_and(|entries| entries.iter().any(|e| !assignments(e).is_empty())))
}

fn is_shown(figma: &FigValue) -> bool {
    figma.get_bool("visible") != Some(false) && figma.get_f64("opacity").is_none_or(|o| o > 0.0)
}

fn assigned_value(assignment: &FigValue) -> Option<Assigned> {
    if let Some(text) = text_value(assignment) {
        return text
            .get_str("characters")
            .map(|text| Assigned::Text(text.to_string()));
    }
    if let Some(guid) = assignment_target(assignment) {
        return FigGuid::from_value(&guid).map(Assigned::Component);
    }
    boolean_value(assignment).map(Assigned::Boolean)
}

/// The property values an instance sets, the last value of each definition.
pub(super) fn assigned_values(
    figma: &FigValue,
    aliases: &HashMap<FigGuid, FigGuid>,
) -> Vec<(FigGuid, Assigned)> {
    let own = assignments(figma);
    let outer = figma.get_array(super::ASSIGNED_KEY).unwrap_or_default();
    let mut out: Vec<(FigGuid, Assigned)> = Vec::new();
    for assignment in own.iter().chain(outer) {
        let Some(def) = assigned_definition(assignment) else {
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
    fn walk(
        &mut self,
        node: &'t TreeNode,
        parent: Option<&FigValue>,
        owner: Option<usize>,
        ids: &HashMap<String, String>,
    ) {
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
            let stack = parent.and_then(|parent| parent.get_str("stackMode"));
            if is_in_flow(figma, stack) {
                self.in_flow.insert(guid);
            }
        }
        for child in &node.children {
            self.walk(child, Some(figma), owner, ids);
        }
        if let Some(guid) = guid.filter(|_| owner.is_none()) {
            self.read_set(node, guid);
        }
    }

    fn read_definitions(&mut self, figma: &FigValue, holder: Option<FigGuid>) {
        let Some(holder) = holder else { return };
        for definition in definitions(figma) {
            if let Some(parent) = definition.parent {
                self.aliases.insert(definition.id, parent);
            }
            if definition.is_deleted {
                self.deleted.insert(definition.id);
                continue;
            }
            self.declared.entry(holder).or_default().push(definition.id);
            self.declarations.insert(
                definition.id,
                Declaration {
                    raw_name: definition.name.map(str::to_string),
                    kind: definition.kind,
                    preferred: definition.preferred.iter().map(|k| k.to_string()).collect(),
                },
            );
        }
    }

    fn is_deleted(&self, def: FigGuid) -> bool {
        self.deleted.contains(&def) || self.deleted.contains(&canonical(&self.aliases, def))
    }

    fn read_bindings(&mut self, figma: &FigValue, layer: FigGuid, owner: usize) {
        let name = figma.get_str("name").unwrap_or("");
        for reference in references(figma) {
            let field = match reference.field {
                NodeField::Text => SourceField::Content,
                NodeField::Visible => SourceField::Visible,
                NodeField::Component => SourceField::Component,
                NodeField::Unsupported => {
                    self.report.add(Row::UnknownField {
                        component: self.components[owner].name.clone(),
                        layer: name.to_string(),
                    });
                    continue;
                }
            };
            self.bindings[owner].push(Binding {
                def: reference.def,
                layer,
                field,
                fallback_name: reference.fallback_name.unwrap_or(name).to_string(),
            });
        }
        if figma.get_str("type") != Some("INSTANCE") {
            return;
        }
        // A nested instance may take a value from its owner's property.
        for assignment in assignments(figma) {
            let defs = assigned_definition(assignment).zip(outer_definition(assignment));
            if let Some((inner, outer)) = defs {
                self.bindings[owner].push(Binding {
                    def: outer,
                    layer,
                    field: SourceField::Nested(inner),
                    fallback_name: name.to_string(),
                });
            }
        }
    }

    /// The combination a variant stands for: what its definitions say, else
    /// its `axis=value, …` name.
    fn variant_pairs(&self, figma: &FigValue) -> Option<Vec<(String, String)>> {
        let specs = figma.get_array("variantPropSpecs").unwrap_or_default();
        let pairs: Option<Vec<_>> = specs
            .iter()
            .map(|spec| {
                let def = spec.get("propDefId").and_then(FigGuid::from_value)?;
                let def = canonical(&self.aliases, def);
                let axis = self.declarations.get(&def)?.raw_name.clone()?;
                Some((axis, spec.get_str("value")?.to_string()))
            })
            .collect();
        if let Some(pairs) = pairs.filter(|pairs| !pairs.is_empty()) {
            return Some(pairs);
        }
        let pairs = figma.get_str("name").and_then(parse_variant_name)?;
        let is_plain = pairs.iter().all(|(_, value)| !value.contains('='));
        is_plain.then(|| pairs.into_iter().collect())
    }

    /// A frame Figma marks as a state group is a variant set.
    fn read_set(&mut self, node: &'t TreeNode, guid: FigGuid) {
        if node.figma.get_bool("isStateGroup") != Some(true) {
            return;
        }
        let mut members = Vec::new();
        for child in &node.children {
            let figma = &child.figma;
            let index = guid_of(figma).and_then(|guid| self.by_guid.get(&guid).copied());
            if let Some((index, pairs)) = index.zip(self.variant_pairs(figma)) {
                let (x, y) = crate::common::extract_position(figma);
                members.push((is_shown(figma), y, x, index, pairs));
            }
        }
        members.retain(|(shown, ..)| *shown);
        // Figma's default variant is the one at the top left.
        members.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)));
        let mut set = SetSource::default();
        let orders = node.figma.get_array("stateGroupPropertyValueOrders");
        for order in orders.unwrap_or_default() {
            let Some(axis) = order.get_str("property") else {
                continue;
            };
            let values = order.get_array("values").unwrap_or_default();
            let values = values.iter().filter_map(FigValue::as_str);
            if set
                .orders
                .insert(axis.to_string(), values.map(str::to_string).collect())
                .is_none()
            {
                set.axes.push(axis.to_string());
            }
        }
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
            let is_gone = self.is_deleted(def);
            let def = canonical(&self.aliases, def);
            if !is_gone && !order.contains(&def) {
                order.push(def);
            }
        }
        // Definitions first; then what is only known from a binding.
        let mut bound: HashMap<FigGuid, Vec<(usize, &Binding)>> = HashMap::new();
        for member in members {
            for binding in &bindings[*member] {
                if self.is_deleted(binding.def) {
                    continue;
                }
                let def = canonical(&self.aliases, binding.def);
                if !order.contains(&def) {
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
            let declaration = self.declarations.get(&def);
            let declared_kind = declaration.and_then(|d| d.kind);
            let known = declaration.and_then(|d| property_name(d.raw_name.as_deref()?));
            let owner = &self.components[members[0]].name;
            if uses.is_empty() {
                // No layer refers to an axis.
                let is_axis = declared_kind == Some(PropType::Variant);
                if let Some(name) = known.filter(|name| !is_axis && !axes.contains(name)) {
                    let (component, property) = (owner.clone(), name);
                    self.report
                        .add(if declared_kind == Some(PropType::Unsupported) {
                            Row::UnsupportedType {
                                component,
                                property,
                            }
                        } else {
                            Row::NotBound {
                                component,
                                property,
                            }
                        });
                }
                continue;
            }
            let name = known.unwrap_or_else(|| {
                let fallback = uses
                    .iter()
                    .find_map(|(_, b)| property_name(&b.fallback_name));
                let name = fallback.unwrap_or_else(|| "Property".to_string());
                self.report.add(Row::NoDefinition {
                    component: owner.clone(),
                    property: name.clone(),
                });
                name
            });
            let name = unique_name(&name, &mut used);
            let kind = match declared_kind {
                Some(PropType::Text) => Some(ComponentPropertyType::Text),
                Some(PropType::Boolean) => Some(ComponentPropertyType::Boolean),
                Some(PropType::InstanceSwap) => Some(ComponentPropertyType::Instance),
                Some(PropType::Variant | PropType::Unsupported) | None => {
                    uses.iter().find_map(|(_, binding)| binding.field.kind())
                }
            };
            let mut preferred: Vec<String> = Vec::new();
            let mut missing = 0;
            for key in declaration.into_iter().flat_map(|d| &d.preferred) {
                match self.keys.get(key.as_str()) {
                    Some(id) if !preferred.contains(id) => preferred.push(id.clone()),
                    Some(_) => {}
                    None => missing += 1,
                }
            }
            if missing > 0 {
                self.report.add_many(
                    Row::PreferredNotImported {
                        component: owner.clone(),
                        property: name.clone(),
                    },
                    missing,
                );
            }
            for member in members {
                let bindings = uses
                    .iter()
                    .filter(|(owner, _)| owner == member)
                    .map(|(_, binding)| (binding.layer, binding.field))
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
