//! A converted master: what its instances are compared with, and the
//! properties it can really declare once its layers are known.

use super::report::{Flat, Report, Row, Unbound};
use super::source::SourceField;
use super::ComponentLinks;
use crate::figma_types::FigGuid;
use de_editor_core::PenNodeExt;
use jian_ops_schema::component_props::{
    BindingField, ComponentProperties, ComponentProperty, ComponentPropertyType, PropertyBinding,
};
use jian_ops_schema::node::text::TextContent;
use jian_ops_schema::node::{PenNode, PenNodeBase};
use serde::Serialize;
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// A property the master declares.
#[derive(Debug, Clone)]
pub(super) struct Declared {
    pub name: String,
    pub def: FigGuid,
    pub kind: ComponentPropertyType,
    pub default: Option<Value>,
    pub bind: Vec<PropertyBinding>,
    pub preferred: Vec<String>,
}

/// A finished master.
pub(super) struct Master {
    /// The master's own frame, without its children.
    pub frame: PenNode,
    /// `frame` without its base and what makes it a master; an instance that
    /// changes no size or paint compares equal to it.
    pub bare: PenNode,
    pub children: Vec<PenNode>,
    /// Every container inside, without its children.
    pub shallow: HashMap<String, PenNode>,
    pub properties: Vec<Declared>,
    /// Which properties drive a layer, by layer id.
    pub driven: HashMap<String, Vec<(usize, BindingField)>>,
    /// The layers instances were compared with, as JSON objects, by id; the
    /// frame's own fields are under [`BARE_KEY`] and [`BASE_KEY`].
    json: RefCell<HashMap<String, Rc<Patch>>>,
}

/// Cache key of [`Master::bare`]; no node id is spelled like it.
pub(super) const BARE_KEY: &str = "#bare";
/// Cache key of the master frame's base.
pub(super) const BASE_KEY: &str = "#base";

/// A partial node.
pub(super) type Patch = Map<String, Value>;

pub(super) fn json(value: &impl Serialize) -> Result<Patch, Flat> {
    match serde_json::to_value(value) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err(Flat::Format),
    }
}

/// Masters that are finished, by component.
pub(super) type Masters = HashMap<usize, Master>;

/// Take the children of a converted container out.
pub(super) fn take_children(node: &mut PenNode) -> Option<Vec<PenNode>> {
    match node {
        PenNode::Frame(frame) => frame.children.take(),
        PenNode::Group(group) => group.children.take(),
        _ => None,
    }
}

/// Put them back; an empty list is no list, as conversion writes it.
pub(super) fn put_children(node: &mut PenNode, children: Option<Vec<PenNode>>) {
    let children = children.filter(|children| !children.is_empty());
    match node {
        PenNode::Frame(frame) => frame.children = children,
        PenNode::Group(group) => group.children = children,
        _ => {}
    }
}

fn collect_shallow(nodes: &mut [PenNode], out: &mut HashMap<String, PenNode>) {
    for node in nodes {
        let Some(mut children) = take_children(node) else {
            continue;
        };
        out.insert(node.id_str().to_string(), node.clone());
        collect_shallow(&mut children, out);
        put_children(node, Some(children));
    }
}

/// The text a text layer shows.
pub(super) fn plain_text(content: &TextContent) -> String {
    match content {
        TextContent::Plain(text) => text.clone(),
        TextContent::Styled(runs) => runs.iter().map(|run| run.text.as_str()).collect(),
    }
}

/// The value `field` of `node` has, `None` when the node has no such field.
pub(super) fn shown_value(
    node: &PenNode,
    field: &BindingField,
    links: &ComponentLinks,
    masters: &Masters,
) -> Option<Value> {
    match (field, node) {
        (BindingField::Content, PenNode::Text(text)) => {
            Some(Value::String(plain_text(&text.content)))
        }
        (BindingField::Visible, _) => Some(Value::Bool(node.base().visible.unwrap_or(true))),
        (BindingField::Ref, PenNode::Ref(reference)) => {
            Some(Value::String(reference.target.clone()))
        }
        (BindingField::Prop(name), PenNode::Ref(reference)) => reference
            .props
            .as_ref()
            .and_then(|props| props.get(name))
            .cloned()
            .or_else(|| {
                target_property(&reference.target, links, masters, |p| p.name == *name)?
                    .default
                    .clone()
            }),
        _ => None,
    }
}

fn target_property<'m>(
    target: &str,
    links: &ComponentLinks,
    masters: &'m Masters,
    matches: impl Fn(&Declared) -> bool,
) -> Option<&'m Declared> {
    let index = links.component_by_id(target)?;
    masters.get(&index)?.properties.iter().find(|p| matches(p))
}

impl Master {
    /// Finish a master whose nested instances are linked already.
    pub fn build(
        component: usize,
        frame: PenNode,
        mut children: Vec<PenNode>,
        links: &ComponentLinks,
        masters: &Masters,
        report: &mut Report,
    ) -> Self {
        let mut bare = frame.clone();
        *bare.base_mut() = PenNodeBase::default();
        if let PenNode::Frame(bare) = &mut bare {
            bare.reusable = None;
        }
        let mut shallow = HashMap::new();
        collect_shallow(&mut children, &mut shallow);
        let properties = declare(component, &children, links, masters, report);
        let mut driven: HashMap<String, Vec<(usize, BindingField)>> = HashMap::new();
        for (index, property) in properties.iter().enumerate() {
            for binding in &property.bind {
                driven
                    .entry(binding.node.clone())
                    .or_default()
                    .push((index, binding.field.clone()));
            }
        }
        Self {
            frame,
            bare,
            children,
            shallow,
            properties,
            driven,
            json: RefCell::default(),
        }
    }

    /// `value`, a part of this master, as a JSON object, made once.
    pub fn json(&self, key: &str, value: &impl Serialize) -> Result<Rc<Patch>, Flat> {
        if let Some(known) = self.json.borrow().get(key) {
            return Ok(Rc::clone(known));
        }
        let made = Rc::new(json(value)?);
        self.json
            .borrow_mut()
            .insert(key.to_string(), Rc::clone(&made));
        Ok(made)
    }

    /// The `componentProperties` to write on the master.
    pub fn component_properties(&self) -> Option<ComponentProperties> {
        let properties: ComponentProperties = self
            .properties
            .iter()
            .map(|property| {
                let preferred =
                    (!property.preferred.is_empty()).then(|| property.preferred.clone());
                (
                    property.name.clone(),
                    ComponentProperty {
                        kind: property.kind.clone(),
                        default: property.default.clone(),
                        bind: property.bind.clone(),
                        preferred,
                    },
                )
            })
            .collect();
        (!properties.is_empty()).then_some(properties)
    }
}

fn index_layers<'n>(
    nodes: &'n [PenNode],
    links: &ComponentLinks,
    out: &mut HashMap<FigGuid, &'n PenNode>,
) {
    for node in nodes {
        if let Some(origin) = links.origin(node) {
            out.entry(origin).or_insert(node);
        }
        index_layers(node.children().map_or(&[][..], Vec::as_slice), links, out);
    }
}

fn declare(
    component: usize,
    children: &[PenNode],
    links: &ComponentLinks,
    masters: &Masters,
    report: &mut Report,
) -> Vec<Declared> {
    let source = &links.components[component];
    if source.properties.is_empty() {
        return Vec::new();
    }
    let mut layers = HashMap::new();
    index_layers(children, links, &mut layers);
    let mut out = Vec::new();
    for property in &source.properties {
        let mut kind = property.kind.clone();
        let mut bind: Vec<PropertyBinding> = Vec::new();
        let mut default = None;
        for (layer, field) in &property.bindings {
            let absent = if *field == SourceField::Visible && links.in_flow.contains(layer) {
                Unbound::HiddenInFlow
            } else {
                Unbound::NoLayer
            };
            let bound = layers
                .get(layer)
                .ok_or(absent)
                .and_then(|node| bind_layer(node, *field, links, masters));
            let why = match bound {
                Ok((node, field, field_kind)) => {
                    if kind.get_or_insert_with(|| field_kind.clone()) == &field_kind {
                        if default.is_none() {
                            default = shown_value(node, &field, links, masters);
                        }
                        let binding = PropertyBinding {
                            node: node.id_str().to_string(),
                            field,
                        };
                        if !bind.contains(&binding) {
                            bind.push(binding);
                        }
                        continue;
                    }
                    Unbound::OtherType
                }
                Err(why) => why,
            };
            report.add(Row::BindingDropped {
                component: source.name.clone(),
                property: property.name.clone(),
                why,
            });
        }
        // A variant that has no layer for a property of its set still lists
        // it, so its instances keep the value. A property that lost all its
        // layers would be an input that does nothing.
        let Some(kind) = kind.filter(|_| !bind.is_empty() || property.bindings.is_empty()) else {
            continue;
        };
        let preferred = property
            .preferred
            .iter()
            .filter(|id| links.is_master(id))
            .cloned()
            .collect();
        out.push(Declared {
            name: property.name.clone(),
            def: property.def,
            kind,
            default,
            bind,
            preferred,
        });
    }
    out
}

fn bind_layer<'n>(
    node: &'n PenNode,
    field: SourceField,
    links: &ComponentLinks,
    masters: &Masters,
) -> Result<(&'n PenNode, BindingField, ComponentPropertyType), Unbound> {
    let bound = match (field, node) {
        (SourceField::Content, PenNode::Text(_)) => {
            (BindingField::Content, ComponentPropertyType::Text)
        }
        (SourceField::Visible, _) => (BindingField::Visible, ComponentPropertyType::Boolean),
        (SourceField::Component, PenNode::Ref(_)) => {
            (BindingField::Ref, ComponentPropertyType::Instance)
        }
        (SourceField::Nested(inner), PenNode::Ref(reference)) => {
            let inner = links.canonical(inner);
            let property = target_property(&reference.target, links, masters, |p| p.def == inner)
                .ok_or(Unbound::WrongLayer)?;
            (
                BindingField::Prop(property.name.clone()),
                property.kind.clone(),
            )
        }
        _ => return Err(Unbound::WrongLayer),
    };
    Ok((node, bound.0, bound.1))
}
