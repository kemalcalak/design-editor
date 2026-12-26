//! The rows of the property panel's Properties section (#367).
//!
//! - An instance shows one input per property of its master: a text field
//!   (text, colour), a switch (boolean) or a
//!   button that steps through the preferred components (instance).
//! - A master lists its properties: the name field renames one, `×`
//!   removes it.
//! - A node inside a master offers one "… property" button per field it
//!   can drive (text content, visibility, nested instance, fill).
//!
//! [`PropRowsLayout`] is the copyable shape the layout walkers share with
//! paint, so rows, inputs and hit rects cannot drift apart.

use de_editor_core::component_props::{PanelPropRow, PanelProperties};
use de_editor_core::PropertyFocus;
use jian_ops_schema::component_props::{BindingField, ComponentPropertyType};

use crate::theme::Theme;
use crate::widgets::chrome_density::metrics;
use crate::widgets::icons::Icon;
use crate::widgets::property_panel_action::PropertyPanelAction;
use crate::widgets::property_panel_field as field;
use crate::widgets::property_panel_inputs::{
    create_component_btn_h, pad_x, paint_icon_button, paint_select, ROW_GAP,
};
use crate::widgets::property_panel_instance::{accent_text, paint_row};
use crate::widgets::property_panel_sections::{EditContext, PropertyLabels};
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};

/// Between a row's name and its control.
const NAME_GAP: f32 = 8.0;
const SWITCH_W: f32 = 30.0;
const SWITCH_H: f32 = 18.0;

/// One row's vertical advance, the same as the Component section's buttons.
pub fn prop_row_step() -> f32 {
    create_component_btn_h() + ROW_GAP
}
/// Width of a master row's remove button.
fn remove_w() -> f32 {
    create_component_btn_h()
}
/// Most rows the block lays out; the bit masks below hold one bit each.
pub const MAX_PROP_ROWS: usize = 32;

/// A field a node inside a master can turn into a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindOffer {
    Content,
    Visible,
    Ref,
    Fill,
    /// A frame's children become a slot (#376).
    Slot,
}

impl BindOffer {
    pub fn field(self) -> BindingField {
        match self {
            Self::Content => BindingField::Content,
            Self::Visible => BindingField::Visible,
            Self::Ref => BindingField::Ref,
            Self::Fill => BindingField::Fill,
            Self::Slot => de_editor_core::component_props::slot_field(),
        }
    }

    fn from_field(field: &BindingField) -> Option<Self> {
        Some(match field {
            BindingField::Content => Self::Content,
            BindingField::Visible => Self::Visible,
            BindingField::Ref => Self::Ref,
            BindingField::Fill => Self::Fill,
            other if *other == de_editor_core::component_props::slot_field() => Self::Slot,
            _ => return None,
        })
    }

    fn label(self, labels: &PropertyLabels) -> &'static str {
        match self {
            Self::Content => labels.text_property,
            Self::Visible => labels.visibility_property,
            Self::Ref => labels.instance_property,
            Self::Fill => labels.color_property,
            Self::Slot => labels.slot_property,
        }
    }
}

/// The rows' shape, without their text: what the walkers need.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PropRowsLayout {
    #[default]
    None,
    /// Instance inputs; bit `i` of `text` = row `i` is a text field, of
    /// `toggle` = a switch; any other row steps through components.
    Instance { count: u8, text: u32, toggle: u32 },
    /// Master rows: a name field and a remove button each.
    Master { count: u8 },
    /// "… property" offers on a node inside a master.
    Bind { offers: [Option<BindOffer>; 4] },
}

impl PropRowsLayout {
    pub fn of(properties: &PanelProperties) -> Self {
        match properties {
            PanelProperties::None => Self::None,
            PanelProperties::Instance(rows) => {
                let mut text = 0;
                let mut toggle = 0;
                for (index, row) in rows.iter().take(MAX_PROP_ROWS).enumerate() {
                    match row.kind {
                        ComponentPropertyType::Text | ComponentPropertyType::Color => {
                            text |= 1 << index
                        }
                        ComponentPropertyType::Boolean => toggle |= 1 << index,
                        _ => {}
                    }
                }
                Self::Instance {
                    count: rows.len().min(MAX_PROP_ROWS) as u8,
                    text,
                    toggle,
                }
            }
            PanelProperties::Master(rows) => Self::Master {
                count: rows.len().min(MAX_PROP_ROWS) as u8,
            },
            PanelProperties::Bindable(fields) => {
                let mut offers = [None; 4];
                for (slot, field) in offers
                    .iter_mut()
                    .zip(fields.iter().filter_map(BindOffer::from_field))
                {
                    *slot = Some(field);
                }
                Self::Bind { offers }
            }
        }
    }

    /// Rows laid out.
    pub fn rows(&self) -> usize {
        match self {
            Self::None => 0,
            Self::Instance { count, .. } | Self::Master { count } => *count as usize,
            Self::Bind { offers } => offers.iter().flatten().count(),
        }
    }
}

/// Whether `action` is one of the component-property actions, or a
/// variant (#368) or slot (#376) action, which dispatch the same way.
pub fn is_action(action: &PropertyPanelAction) -> bool {
    crate::widgets::property_panel_variants::is_action(action)
        || crate::widgets::property_panel_slots::is_action(action)
        || matches!(
            action,
            PropertyPanelAction::ToggleInstanceProp(_)
                | PropertyPanelAction::CycleInstanceProp(_)
                | PropertyPanelAction::RemoveComponentProperty(_)
                | PropertyPanelAction::BindComponentProperty(_)
        )
}

/// Apply a component-property action to the real instance or master
/// (each write is its own undo step). False for any other action.
pub fn apply_action(state: &mut de_editor_core::EditorState, action: &PropertyPanelAction) -> bool {
    if crate::widgets::property_panel_variants::is_action(action) {
        return crate::widgets::property_panel_variants::apply_action(state, action);
    }
    if crate::widgets::property_panel_slots::is_action(action) {
        return crate::widgets::property_panel_slots::apply_action(state, action);
    }
    match action {
        PropertyPanelAction::ToggleInstanceProp(index) => {
            state.toggle_selected_instance_prop(*index)
        }
        PropertyPanelAction::CycleInstanceProp(index) => state.cycle_selected_instance_prop(*index),
        PropertyPanelAction::RemoveComponentProperty(index) => {
            state.remove_selected_component_property(*index)
        }
        PropertyPanelAction::BindComponentProperty(offer) => {
            state.bind_selected_to_new_property(offer.field())
        }
        _ => false,
    }
}

/// Row `index`'s full-width rect, rows starting at `top`.
pub fn row_rect(x: f32, top: f32, width: f32, index: usize) -> Rect {
    Rect {
        origin: Point2D::new(x + pad_x(), top + index as f32 * prop_row_step()),
        size: Point2D::new(width - pad_x() * 2.0, create_component_btn_h()),
    }
}

/// A row's name and the control beside it.
pub(crate) fn name_and_control(row: Rect) -> (Rect, Rect) {
    // Never more than half the row, for a panel dragged narrow.
    let column = metrics().label_column.min(row.size.x / 2.0);
    let name = Rect::xywh(row.origin.x, row.origin.y, column - NAME_GAP, row.size.y);
    let control = Rect::xywh(
        row.origin.x + column,
        row.origin.y,
        row.size.x - column,
        row.size.y,
    );
    (name, control)
}

fn control_rect(row: Rect) -> Rect {
    name_and_control(row).1
}

/// A master row's name field and remove button.
fn master_rects(row: Rect) -> (Rect, Rect) {
    let field = Rect {
        origin: row.origin,
        size: Point2D::new(row.size.x - remove_w() - 6.0, row.size.y),
    };
    let remove = Rect {
        origin: Point2D::new(row.origin.x + row.size.x - remove_w(), row.origin.y),
        size: Point2D::new(remove_w(), row.size.y),
    };
    (field, remove)
}

/// The click targets of the rows starting at `top`.
pub fn action_rects(
    layout: PropRowsLayout,
    x: f32,
    top: f32,
    width: f32,
) -> Vec<(PropertyPanelAction, Rect)> {
    let mut out = Vec::new();
    match layout {
        PropRowsLayout::None => {}
        PropRowsLayout::Instance {
            count,
            text,
            toggle,
        } => {
            for index in 0..count as usize {
                if text & (1 << index) != 0 {
                    continue;
                }
                let action = if toggle & (1 << index) != 0 {
                    PropertyPanelAction::ToggleInstanceProp(index)
                } else {
                    PropertyPanelAction::CycleInstanceProp(index)
                };
                out.push((action, control_rect(row_rect(x, top, width, index))));
            }
        }
        PropRowsLayout::Master { count } => {
            for index in 0..count as usize {
                let (_, remove) = master_rects(row_rect(x, top, width, index));
                out.push((PropertyPanelAction::RemoveComponentProperty(index), remove));
            }
        }
        PropRowsLayout::Bind { offers } => {
            for (index, offer) in offers.iter().flatten().enumerate() {
                out.push((
                    PropertyPanelAction::BindComponentProperty(*offer),
                    row_rect(x, top, width, index),
                ));
            }
        }
    }
    out
}

/// The text fields of the rows starting at `top`.
pub fn input_rects(
    layout: PropRowsLayout,
    x: f32,
    top: f32,
    width: f32,
) -> Vec<(PropertyFocus, Rect)> {
    match layout {
        PropRowsLayout::Instance { count, text, .. } => (0..count as usize)
            .filter(|index| text & (1 << index) != 0)
            .map(|index| {
                (
                    PropertyFocus::ComponentProp(index),
                    control_rect(row_rect(x, top, width, index)),
                )
            })
            .collect(),
        PropRowsLayout::Master { count } => (0..count as usize)
            .map(|index| {
                (
                    PropertyFocus::ComponentProp(index),
                    master_rects(row_rect(x, top, width, index)).0,
                )
            })
            .collect(),
        PropRowsLayout::None | PropRowsLayout::Bind { .. } => Vec::new(),
    }
}

/// Paint the rows starting at `top`.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    labels: &PropertyLabels,
    properties: &PanelProperties,
    edit: &EditContext<'_>,
    x: f32,
    top: f32,
    width: f32,
) {
    match properties {
        PanelProperties::None => {}
        PanelProperties::Instance(rows) => {
            for (index, row) in rows.iter().take(MAX_PROP_ROWS).enumerate() {
                let rect = row_rect(x, top, width, index);
                if row.unbound {
                    let name = format!("{} ({})", row.name, labels.unbound_property);
                    paint_name(cx, theme, &name, rect);
                } else {
                    paint_name(cx, theme, &row.name, rect);
                }
                paint_instance_control(cx, theme, row, edit, index, control_rect(rect));
            }
        }
        PanelProperties::Master(rows) => {
            for (index, row) in rows.iter().take(MAX_PROP_ROWS).enumerate() {
                let (field, remove) = master_rects(row_rect(x, top, width, index));
                let focus = PropertyFocus::ComponentProp(index);
                let prefix = if row.unbound {
                    labels.unbound_property
                } else {
                    row.kind.as_str()
                };
                edit.paint_labeled(cx, theme, focus, field, prefix, &row.name, None);
                let color = theme.muted_foreground;
                paint_icon_button(cx, remove, Icon::Minus, 13.0, color);
            }
        }
        PanelProperties::Bindable(fields) => {
            let offers = fields.iter().filter_map(BindOffer::from_field);
            for (index, offer) in offers.enumerate() {
                let rect = row_rect(x, top, width, index);
                let label = offer.label(labels);
                paint_row(cx, theme, rect, label, Icon::Plus, false, None);
            }
        }
    }
}

/// The name of a row, left of its control.
pub(crate) fn paint_name(cx: &mut PaintCx<'_>, theme: &Theme, name: &str, row: Rect) {
    let (rect, _) = name_and_control(row);
    field::paint_in(cx, name, rect, 12.0, 500, theme.muted_foreground);
}

fn paint_instance_control(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    row: &PanelPropRow,
    edit: &EditContext<'_>,
    index: usize,
    rect: Rect,
) {
    match row.kind {
        ComponentPropertyType::Text | ComponentPropertyType::Color => {
            let focus = PropertyFocus::ComponentProp(index);
            edit.paint_labeled(cx, theme, focus, rect, "", &row.display(), None);
        }
        ComponentPropertyType::Boolean => {
            let track = Rect::xywh(
                rect.origin.x + rect.size.x - SWITCH_W,
                rect.origin.y + (rect.size.y - SWITCH_H) / 2.0,
                SWITCH_W,
                SWITCH_H,
            );
            jian_widgets::components::switch::Switch {
                on: row.value.as_bool().unwrap_or(true),
                enabled: true,
                hovered: false,
                pressed: false,
            }
            .paint(
                cx.backend,
                track,
                &crate::widgets::button::tokens_from_theme(theme),
            );
        }
        _ => {
            let lead = Some((Icon::Component, accent_text(theme)));
            // A press shows the next component, so not a list's chevron.
            let mark = Icon::ChevronsUpDown;
            paint_select(cx, theme, rect, lead, &row.display(), mark);
        }
    }
}
