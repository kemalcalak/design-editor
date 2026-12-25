//! Variant rows of the property panel's Component section (#368).
//!
//! - An instance of a variant: one dropdown per axis at the top of the
//!   block (the shared Interactions popover lists the axis's values), plus
//!   a "nearest variant" note when no master has the combination.
//! - A variant master: its value per axis (the field renames the value
//!   across the set), then "Add variant".
//! - A component set: its axis names (the field renames the axis), then
//!   "Add variant" and "Add axis".
//! - Several masters outside any set: "Combine as variants".
//!
//! The rows close the section; [`VariantRowsLayout`]
//! is the copyable shape the layout walkers share with paint.

use de_editor_core::component_set::PanelVariants;
use de_editor_core::interaction_edit::InteractionMenuTarget;
use de_editor_core::PropertyFocus;

use crate::theme::Theme;
use crate::widgets::icons::Icon;
use crate::widgets::property_panel_action::PropertyPanelAction;
use crate::widgets::property_panel_component_props::{self as props};
use crate::widgets::property_panel_field as field;
use crate::widgets::property_panel_inputs::paint_dropdown;
use crate::widgets::property_panel_instance::paint_row;
use crate::widgets::property_panel_sections::{EditContext, PropertyLabels};
use crate::widgets::PaintCx;
use crate::Rect;

/// What a variant row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariantAction {
    /// Show value `value` of axis `axis` on the selected instance.
    SetInstance { axis: usize, value: usize },
    /// Add a variant to the selected set or the set of the selected master.
    Add,
    /// Add an axis to the selected set.
    AddAxis,
    /// Combine the selected masters into a component set.
    Combine,
}

/// Most axis rows laid out.
pub const MAX_AXIS_ROWS: usize = 16;

/// The rows' shape, without their text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VariantRowsLayout {
    #[default]
    None,
    /// One dropdown per axis, plus a note row when `fallback`.
    Instance { axes: u8, fallback: bool },
    /// One value field per axis, then Add variant.
    Master { axes: u8 },
    /// One axis-name field per axis, then Add variant and Add axis.
    Set { axes: u8 },
    /// Combine as variants.
    Combine,
}

/// A button row's action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ButtonRow {
    AddVariant,
    AddAxis,
    Combine,
}

impl VariantRowsLayout {
    pub fn of(variants: &PanelVariants) -> Self {
        let count = |axes: &[_]| axes.len().min(MAX_AXIS_ROWS) as u8;
        match variants {
            PanelVariants::None => Self::None,
            PanelVariants::Instance { axes, fallback } => Self::Instance {
                axes: count(axes),
                fallback: *fallback,
            },
            PanelVariants::Master { axes, .. } => Self::Master { axes: count(axes) },
            PanelVariants::Set { axes, .. } => Self::Set { axes: count(axes) },
            PanelVariants::Combine { .. } => Self::Combine,
        }
    }

    fn axes(&self) -> usize {
        match self {
            Self::Instance { axes, .. } | Self::Master { axes } | Self::Set { axes } => {
                *axes as usize
            }
            _ => 0,
        }
    }

    /// The button rows after the axis rows.
    fn buttons(&self) -> &'static [ButtonRow] {
        match self {
            Self::Master { .. } => &[ButtonRow::AddVariant],
            Self::Set { .. } => &[ButtonRow::AddVariant, ButtonRow::AddAxis],
            Self::Combine => &[ButtonRow::Combine],
            _ => &[],
        }
    }

    /// Rows laid out.
    pub fn rows(&self) -> usize {
        let note = matches!(self, Self::Instance { fallback: true, .. }) as usize;
        self.axes() + note + self.buttons().len()
    }
}

/// Whether `action` is one of the variant actions.
pub fn is_action(action: &PropertyPanelAction) -> bool {
    matches!(action, PropertyPanelAction::Variant(_))
}

/// Apply a variant action (each write is its own undo step). False for
/// any other action.
pub fn apply_action(state: &mut de_editor_core::EditorState, action: &PropertyPanelAction) -> bool {
    let PropertyPanelAction::Variant(action) = action else {
        return false;
    };
    let result = match action {
        VariantAction::SetInstance { axis, value } => {
            state.editor_ui.close_interaction_menu();
            state.set_selected_instance_variant(*axis, *value)
        }
        VariantAction::Add => state.add_variant_to_selected_set(),
        VariantAction::AddAxis => state.add_axis_to_selected_set(),
        VariantAction::Combine => state.combine_selected_as_variants(),
    };
    matches!(result, Some(Ok(_)))
}

/// The popover rows for axis `index` of the selected instance.
pub fn axis_menu_rows(
    variants: &PanelVariants,
    index: usize,
) -> Vec<(PropertyPanelAction, String)> {
    let Some(axis) = variants.axes().get(index) else {
        return Vec::new();
    };
    axis.values
        .iter()
        .enumerate()
        .map(|(value, name)| {
            (
                PropertyPanelAction::Variant(VariantAction::SetInstance { axis: index, value }),
                name.clone(),
            )
        })
        .collect()
}

/// Row `index`'s rect.
fn row(x: f32, top: f32, width: f32, index: usize) -> Rect {
    props::row_rect(x, top, width, index)
}

/// The right part of a row, after its name.
fn control_rect(row: Rect) -> Rect {
    props::name_and_control(row).1
}

fn button_action(button: ButtonRow) -> PropertyPanelAction {
    match button {
        ButtonRow::AddVariant => PropertyPanelAction::Variant(VariantAction::Add),
        ButtonRow::AddAxis => PropertyPanelAction::Variant(VariantAction::AddAxis),
        ButtonRow::Combine => PropertyPanelAction::Variant(VariantAction::Combine),
    }
}

/// The click targets of the rows starting at `top`.
pub fn action_rects(
    layout: VariantRowsLayout,
    x: f32,
    top: f32,
    width: f32,
) -> Vec<(PropertyPanelAction, Rect)> {
    let mut out = Vec::new();
    if let VariantRowsLayout::Instance { axes, .. } = layout {
        for index in 0..axes as usize {
            out.push((
                PropertyPanelAction::ToggleInteractionMenu(InteractionMenuTarget::VariantAxis(
                    index,
                )),
                control_rect(row(x, top, width, index)),
            ));
        }
    }
    let first_button = layout.axes();
    for (offset, button) in layout.buttons().iter().enumerate() {
        out.push((
            button_action(*button),
            row(x, top, width, first_button + offset),
        ));
    }
    out
}

/// The text fields of the rows starting at `top`.
pub fn input_rects(
    layout: VariantRowsLayout,
    x: f32,
    top: f32,
    width: f32,
) -> Vec<(PropertyFocus, Rect)> {
    match layout {
        VariantRowsLayout::Master { axes } => (0..axes as usize)
            .map(|index| {
                (
                    PropertyFocus::VariantText(index),
                    control_rect(row(x, top, width, index)),
                )
            })
            .collect(),
        VariantRowsLayout::Set { axes } => (0..axes as usize)
            .map(|index| (PropertyFocus::VariantText(index), row(x, top, width, index)))
            .collect(),
        _ => Vec::new(),
    }
}

/// The draft a focused variant field starts with.
pub fn initial_text(variants: &PanelVariants, index: usize) -> String {
    match variants {
        PanelVariants::Set { axes, .. } => axes.get(index).map(|a| a.name.clone()),
        PanelVariants::Master { axes, .. } => axes.get(index).map(|a| a.current.clone()),
        _ => None,
    }
    .unwrap_or_default()
}

/// Paint the rows starting at `top`.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    labels: &PropertyLabels,
    variants: &PanelVariants,
    edit: &EditContext<'_>,
    x: f32,
    top: f32,
    width: f32,
) {
    let layout = VariantRowsLayout::of(variants);
    for (index, axis) in variants.axes().iter().take(MAX_AXIS_ROWS).enumerate() {
        let rect = row(x, top, width, index);
        let focus = PropertyFocus::VariantText(index);
        match variants {
            PanelVariants::Instance { .. } => {
                props::paint_name(cx, theme, &axis.name, rect);
                paint_dropdown(cx, theme, control_rect(rect), &axis.current);
            }
            PanelVariants::Master { .. } => {
                props::paint_name(cx, theme, &axis.name, rect);
                let field = control_rect(rect);
                edit.paint_labeled(cx, theme, focus, field, "", &axis.current, None);
            }
            PanelVariants::Set { .. } => {
                edit.paint_labeled(cx, theme, focus, rect, "⇄", &axis.name, None);
            }
            _ => {}
        }
    }
    if matches!(layout, VariantRowsLayout::Instance { fallback: true, .. }) {
        let rect = row(x, top, width, layout.axes());
        let color = theme.muted_foreground;
        field::paint_in(cx, labels.nearest_variant, rect, 11.0, 400, color);
    }
    for (offset, button) in layout.buttons().iter().enumerate() {
        let rect = row(x, top, width, layout.axes() + offset);
        let label = match button {
            ButtonRow::AddVariant => labels.add_variant,
            ButtonRow::AddAxis => labels.add_variant_axis,
            ButtonRow::Combine => labels.combine_variants,
        };
        let accent = matches!(button, ButtonRow::Combine);
        paint_row(cx, theme, rect, label, Icon::Plus, accent, None);
    }
}
