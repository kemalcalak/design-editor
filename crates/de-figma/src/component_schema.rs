//! Component-property records, under the names Figma's own schema gives them.
//!
//! The schema travels inside every `.fig`:
//! - a layer (`NodeChange`) holds `componentPropDefs` (on a component or a
//!   set), `componentPropRefs` (on the layer a property drives) and
//!   `componentPropAssignments` (on an instance or one of its overrides);
//! - `ComponentPropDef`: `id`, `name`, `type`, `initialValue`, `varValue`,
//!   `parentPropDefId`, `preferredValues`, `isDeleted`;
//! - `ComponentPropRef`: `defID`, `componentPropNodeField`,
//!   `zombieFallbackName`, `isDeleted`;
//! - `ComponentPropAssignment`: `defID`, `value`, `varValue`.

use crate::figma_types::FigGuid;
use crate::kiwi::FigValue;
use std::collections::HashMap;

/// How far a chain of definitions standing for each other is followed.
const MAX_ALIAS_HOPS: usize = 8;

/// `ComponentPropType`, as far as the import knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PropType {
    Boolean,
    Text,
    InstanceSwap,
    /// An axis of a component set.
    Variant,
    /// `COLOR`, `NUMBER`, `IMAGE`, `SLOT` and later additions.
    Unsupported,
}

/// A `ComponentPropDef`.
pub(crate) struct Definition<'a> {
    pub id: FigGuid,
    pub name: Option<&'a str>,
    pub kind: Option<PropType>,
    /// The definition of the set this one of a variant stands for.
    pub parent: Option<FigGuid>,
    pub is_deleted: bool,
    /// The component keys offered for a swap.
    pub preferred: Vec<&'a str>,
    record: &'a FigValue,
}

impl Definition<'_> {
    /// The value an instance shows that sets none, as an assignment.
    pub fn initial(&self) -> Option<FigValue> {
        let fields: Vec<_> = [("initialValue", "value"), ("varValue", "varValue")]
            .into_iter()
            .filter_map(|(from, to)| Some((to.into(), self.record.get(from)?.clone())))
            .collect();
        (!fields.is_empty()).then_some(FigValue::Object(fields))
    }
}

fn guid(record: &FigValue, field: &str) -> Option<FigGuid> {
    record.get(field).and_then(FigGuid::from_value)
}

fn is_deleted(record: &FigValue) -> bool {
    record.get_bool("isDeleted") == Some(true)
}

/// The definitions a component or a set declares, deleted ones included.
pub(crate) fn definitions(figma: &FigValue) -> impl Iterator<Item = Definition<'_>> {
    let records = figma.get_array("componentPropDefs").unwrap_or_default();
    records.iter().filter_map(|record| {
        let id = guid(record, "id")?;
        let swaps = record
            .get("preferredValues")
            .and_then(|values| values.get_array("instanceSwapValues"))
            .unwrap_or_default();
        Some(Definition {
            id,
            name: record.get_str("name"),
            kind: record.get_str("type").map(|kind| match kind {
                "BOOL" => PropType::Boolean,
                "TEXT" => PropType::Text,
                "INSTANCE_SWAP" => PropType::InstanceSwap,
                "VARIANT" => PropType::Variant,
                _ => PropType::Unsupported,
            }),
            parent: guid(record, "parentPropDefId").filter(|parent| *parent != id),
            is_deleted: is_deleted(record),
            preferred: swaps
                .iter()
                .filter_map(|swap| swap.get_str("key"))
                .collect(),
            record,
        })
    })
}

/// The layer field a reference drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeField {
    Text,
    Visible,
    Component,
    /// `INHERIT_FILL_STYLE_ID`, `SLOT_CONTENT_ID` and later additions.
    Unsupported,
}

/// A live `ComponentPropRef`.
pub(crate) struct Reference<'a> {
    pub def: FigGuid,
    pub field: NodeField,
    /// The property's name, kept for when its definition is gone.
    pub fallback_name: Option<&'a str>,
}

/// The references of a layer that are not deleted.
pub(crate) fn references(figma: &FigValue) -> impl Iterator<Item = Reference<'_>> {
    let records = figma.get_array("componentPropRefs").unwrap_or_default();
    records
        .iter()
        .filter(|record| !is_deleted(record))
        .filter_map(|record| {
            Some(Reference {
                def: guid(record, "defID")?,
                field: match record.get_str("componentPropNodeField") {
                    Some("TEXT_DATA") => NodeField::Text,
                    // The enum's first value, which a writer may leave out.
                    Some("VISIBLE") | None => NodeField::Visible,
                    Some("OVERRIDDEN_SYMBOL_ID") => NodeField::Component,
                    _ => NodeField::Unsupported,
                },
                fallback_name: record.get_str("zombieFallbackName"),
            })
        })
}

/// The assignments an instance or an override entry holds.
pub(crate) fn assignments(holder: &FigValue) -> &[FigValue] {
    const KEY: &str = "componentPropAssignments";
    holder
        .get_array(KEY)
        .or_else(|| holder.get("symbolData")?.get_array(KEY))
        .unwrap_or_default()
}

pub(crate) fn assigned_definition(assignment: &FigValue) -> Option<FigGuid> {
    guid(assignment, "defID")
}

/// The value as a variable holds it (`varValue.value`).
fn variable(assignment: &FigValue) -> Option<&FigValue> {
    assignment.get("varValue")?.get("value")
}

/// The definition of the surrounding component a value is taken from.
pub(crate) fn outer_definition(assignment: &FigValue) -> Option<FigGuid> {
    guid(variable(assignment)?.get("propRefValue")?, "defId")
}

/// The text a value holds, as `TextData`; a variable holds a plain string.
pub(crate) fn text_value(assignment: &FigValue) -> Option<FigValue> {
    let is_text = |text: &&FigValue| text.get_str("characters").is_some();
    let direct = assignment.get("value").and_then(|v| v.get("textValue"));
    if let Some(text) = direct.filter(is_text) {
        return Some(text.clone());
    }
    let variable = variable(assignment)?;
    if let Some(text) = variable.get("textDataValue").filter(is_text) {
        return Some(text.clone());
    }
    let text = variable.get_str("textValue")?;
    Some(FigValue::Object(vec![(
        "characters".into(),
        FigValue::Str(text.to_string()),
    )]))
}

pub(crate) fn boolean_value(assignment: &FigValue) -> Option<bool> {
    let holders = [assignment.get("value"), variable(assignment)];
    let mut holders = holders.into_iter().flatten();
    holders.find_map(|holder| holder.get_bool("boolValue"))
}

/// The definition `def` stands for: a variant's own definition points at the
/// one its set declares.
pub(crate) fn canonical(aliases: &HashMap<FigGuid, FigGuid>, def: FigGuid) -> FigGuid {
    let mut current = def;
    for _ in 0..MAX_ALIAS_HOPS {
        match aliases.get(&current) {
            Some(next) => current = *next,
            None => break,
        }
    }
    current
}
