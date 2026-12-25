//! What the import could not keep as component properties, one warning per
//! kind of loss and component instead of one per instance.

use std::collections::BTreeMap;
use std::fmt;

/// Why an instance stays an expanded frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Flat {
    /// The master is not in the converted document, or contains itself.
    NoMaster,
    /// It holds another instance of its own component.
    Recursive,
    /// It has no layers, so nothing takes its property values.
    NoLayers,
    /// Its layers do not line up with the master's.
    Structure,
    /// It replaces an image, whose bytes instances could not share.
    Image,
    /// A boolean property hides one of its layers inside an auto layout. The
    /// editor keeps the space of a hidden layer there and Figma does not, so
    /// nothing could switch the layer on and off as Figma does.
    HiddenInFlow,
    /// A field did not survive the document format.
    Format,
}

impl fmt::Display for Flat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoMaster => "the component itself was not imported",
            Self::Recursive => "it holds another instance of the same component",
            Self::NoLayers => "the component has no layers to take the property values",
            Self::Structure => "the layers differ from the component's",
            Self::Image => "an image differs from the component's",
            Self::HiddenInFlow => {
                "a property hides a layer of an auto layout, where the editor keeps its space"
            }
            Self::Format => "a field cannot be written as an override",
        })
    }
}

/// Why a layer is not connected to a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Unbound {
    /// The layer was not imported (hidden, merged into a path, …).
    NoLayer,
    /// The layer is hidden inside an auto layout (see [`Flat::HiddenInFlow`])
    /// and was left out, as other hidden layers are.
    HiddenInFlow,
    /// The layer is not a text / an instance, or the instance stayed a frame.
    WrongLayer,
    /// Another binding gave the property a different type.
    OtherType,
}

impl fmt::Display for Unbound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoLayer => "the layer it drives was not imported",
            Self::HiddenInFlow => {
                "it is hidden in an auto layout, where the editor would keep its space"
            }
            Self::WrongLayer => "the layer it drives cannot take the value",
            Self::OtherType => "its layers need different types",
        })
    }
}

/// One kind of loss; equal rows are counted.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Row {
    ComponentNotImported {
        component: String,
    },
    InstanceKeptFlat {
        component: String,
        why: Flat,
    },
    BindingDropped {
        component: String,
        property: String,
        why: Unbound,
    },
    NotBound {
        component: String,
        property: String,
    },
    /// Its type (a colour, a number, a slot, …) is not imported.
    UnsupportedType {
        component: String,
        property: String,
    },
    /// Named after what refers to it.
    NoDefinition {
        component: String,
        property: String,
    },
    UnknownField {
        component: String,
        layer: String,
    },
    /// A preferred component is named by its published key, which Figma leaves
    /// out on components of the file itself.
    PreferredUnknown {
        component: String,
        property: String,
    },
    /// The file sets a value the import does not show.
    ValueNotShown {
        component: String,
        property: String,
        value: String,
    },
}

/// Counted rows.
#[derive(Debug, Default)]
pub(super) struct Report {
    rows: BTreeMap<Row, usize>,
}

impl Report {
    pub fn add(&mut self, row: Row) {
        self.add_many(row, 1);
    }

    pub fn add_many(&mut self, row: Row, count: usize) {
        *self.rows.entry(row).or_default() += count;
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// One warning per row, in a fixed order.
    pub fn into_warnings(self) -> impl Iterator<Item = String> {
        self.rows
            .into_iter()
            .map(|(row, count)| warning(&row, count))
    }
}

fn warning(row: &Row, count: usize) -> String {
    match row {
        Row::ComponentNotImported { component } => format!(
            "{count} instance(s) of \"{component}\" with property values imported as frames: \
             the component is not on an imported page"
        ),
        Row::InstanceKeptFlat { component, why } => {
            format!("{count} instance(s) of \"{component}\" kept without properties: {why}")
        }
        Row::BindingDropped {
            component,
            property,
            why,
        } => format!(
            "Property \"{property}\" of \"{component}\" not connected to {count} layer(s): {why}"
        ),
        Row::NotBound {
            component,
            property,
        } => {
            format!("Property \"{property}\" of \"{component}\" not imported: it drives no layer")
        }
        Row::UnsupportedType {
            component,
            property,
        } => {
            format!("Property \"{property}\" of \"{component}\" not imported: unsupported type")
        }
        Row::NoDefinition {
            component,
            property,
        } => format!(
            "Property \"{property}\" of \"{component}\" named after its layer or reference: \
             the file has no definition for it"
        ),
        Row::UnknownField { component, layer } => format!(
            "{count} property reference(s) on \"{layer}\" in \"{component}\" not imported: \
             unsupported field"
        ),
        Row::PreferredUnknown {
            component,
            property,
        } => format!(
            "{count} preferred value(s) of property \"{property}\" of \"{component}\" left out: \
             no component in the file carries their keys"
        ),
        Row::ValueNotShown {
            component,
            property,
            value,
        } => format!(
            "{count} instance(s) of \"{component}\" set property \"{property}\" to {value}, \
             which the import does not show; the shown value was kept"
        ),
    }
}
