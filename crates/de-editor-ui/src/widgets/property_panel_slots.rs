//! Slot rows in the property panel's component block (#376).
//!
//! An instance shows each slot of its component below its property rows:
//! the slot's name with what is in it, a button that adds a preferred
//! component (a list to pick from when there are several), and "Reset to
//! default" while the instance has content of its own.
//!
//! [`SlotRowsLayout`] is the copyable shape the layout walkers share with
//! paint, so rows and hit rects cannot drift apart.

use de_editor_core::component_props::PanelSlotRow;
use de_editor_core::interaction_edit::InteractionMenuTarget;

use crate::theme::Theme;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel_action::PropertyPanelAction;
use crate::widgets::property_panel_component_props::{self as props, prop_row_step};
use crate::widgets::property_panel_inputs::{input_radius, CREATE_COMPONENT_ICON, INSTANCE_ACCENT};
use crate::widgets::property_panel_sections::PropertyLabels;
use crate::widgets::property_panel_visibility::VisibleSections;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};

/// What a slot row does. `slot` is the row's index among the slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotAction {
    /// Add choice `choice` of the slot's components.
    Add { slot: usize, choice: usize },
    /// Show the component's own content again.
    Reset { slot: usize },
}

/// Most slots laid out; the bit masks below hold one bit each.
pub const MAX_SLOT_ROWS: usize = 16;
/// Most rows the add list shows at once: it does not scroll, and has to fit
/// a short window. A longer list ends in a row that turns to the next page.
pub const MAX_CHOICES: usize = 12;

/// The rows' shape, without their text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SlotRowsLayout {
    count: u8,
    /// Slots with content of their own: they have a reset row.
    filled: u16,
    /// Slots with something to add.
    addable: u16,
    /// Slots whose add button opens a list.
    listed: u16,
}

/// One slot's rects.
struct SlotRects {
    head: Rect,
    add: Rect,
    reset: Option<Rect>,
}

impl SlotRowsLayout {
    pub const EMPTY: Self = Self {
        count: 0,
        filled: 0,
        addable: 0,
        listed: 0,
    };

    pub fn of(slots: &[PanelSlotRow]) -> Self {
        let mut layout = Self {
            count: slots.len().min(MAX_SLOT_ROWS) as u8,
            ..Self::EMPTY
        };
        for (index, slot) in slots.iter().take(MAX_SLOT_ROWS).enumerate() {
            let bit = 1 << index;
            layout.filled |= if slot.filled { bit } else { 0 };
            layout.addable |= if slot.offers == 0 { 0 } else { bit };
            layout.listed |= if slot.offers > 1 { bit } else { 0 };
        }
        layout
    }

    /// Rows laid out.
    pub fn rows(&self) -> usize {
        self.count as usize * 2 + self.filled.count_ones() as usize
    }

    /// Height the rows add to the component block.
    pub fn height(&self) -> f32 {
        self.rows() as f32 * prop_row_step()
    }

    fn rects(&self, x: f32, top: f32, width: f32) -> Vec<SlotRects> {
        let mut next = 0;
        let mut row = || {
            next += 1;
            props::row_rect(x, top, width, next - 1)
        };
        (0..self.count as usize)
            .map(|index| SlotRects {
                head: row(),
                add: row(),
                reset: (self.filled & (1 << index) != 0).then(&mut row),
            })
            .collect()
    }
}

/// Where the slot rows start: below the component-property rows.
pub fn rows_top(visible: &VisibleSections, y: f32) -> f32 {
    crate::widgets::property_panel_variants::props_top(visible, y)
        + visible.component_props.height()
}

/// Whether `action` is one of the slot actions.
pub fn is_action(action: &PropertyPanelAction) -> bool {
    matches!(action, PropertyPanelAction::Slot(_))
}

/// Apply a slot action to the selected instance (its own undo step). False
/// for any other action.
pub fn apply_action(state: &mut de_editor_core::EditorState, action: &PropertyPanelAction) -> bool {
    match action {
        PropertyPanelAction::Slot(SlotAction::Add { slot, choice }) => {
            state.editor_ui.close_interaction_menu();
            state.add_to_selected_slot(*slot, *choice)
        }
        PropertyPanelAction::Slot(SlotAction::Reset { slot }) => state.reset_selected_slot(*slot),
        _ => false,
    }
}

/// The popover rows for slot `slot`: the components it may add, `page` by
/// page when there are more than [`MAX_CHOICES`]. The last row then turns
/// the page and says which part comes next, of how many.
pub fn choice_menu_rows(
    labels: &PropertyLabels,
    choices: &[(String, String)],
    slot: usize,
    page: usize,
) -> Vec<(PropertyPanelAction, String)> {
    let turn_to = |page| {
        PropertyPanelAction::ToggleInteractionMenu(InteractionMenuTarget::SlotContent {
            slot,
            page,
        })
    };
    if choices.is_empty() {
        // Every component left holds this one: the row only closes the list.
        return vec![(turn_to(page), labels.slot_empty.to_string())];
    }
    let all = choices.len();
    let per_page = if all > MAX_CHOICES {
        MAX_CHOICES - 1
    } else {
        MAX_CHOICES
    };
    let add = |(choice, (_, name)): (usize, &(String, String))| {
        (
            PropertyPanelAction::Slot(SlotAction::Add { slot, choice }),
            name.clone(),
        )
    };
    let mut rows: Vec<_> = choices
        .iter()
        .enumerate()
        .skip(page * per_page)
        .take(per_page)
        .map(add)
        .collect();
    if all > per_page {
        let next = page + 1;
        let (next, arrow) = if next * per_page < all {
            (next, "\u{2193}")
        } else {
            (0, "\u{2191}")
        };
        let from = next * per_page;
        let to = (from + per_page).min(all);
        rows.push((
            turn_to(next),
            format!("{arrow} {}\u{2013}{to} / {all}", from + 1),
        ));
    }
    rows
}

/// The click targets of the rows starting at `top`.
pub fn action_rects(
    layout: SlotRowsLayout,
    x: f32,
    top: f32,
    width: f32,
) -> Vec<(PropertyPanelAction, Rect)> {
    let mut out = Vec::new();
    for (slot, rects) in layout.rects(x, top, width).into_iter().enumerate() {
        let bit = 1 << slot;
        if layout.addable & bit != 0 {
            let action = if layout.listed & bit != 0 {
                PropertyPanelAction::ToggleInteractionMenu(InteractionMenuTarget::SlotContent {
                    slot,
                    page: 0,
                })
            } else {
                PropertyPanelAction::Slot(SlotAction::Add { slot, choice: 0 })
            };
            out.push((action, rects.add));
        }
        if let Some(reset) = rects.reset {
            out.push((PropertyPanelAction::Slot(SlotAction::Reset { slot }), reset));
        }
    }
    out
}

/// Paint the rows starting at `top`.
pub fn paint(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    labels: &PropertyLabels,
    slots: &[PanelSlotRow],
    x: f32,
    top: f32,
    width: f32,
) {
    let layout = SlotRowsLayout::of(slots);
    for (slot, rects) in slots.iter().zip(layout.rects(x, top, width)) {
        let content = if !slot.filled {
            labels.slot_default.to_string()
        } else if slot.content.is_empty() {
            labels.slot_empty.to_string()
        } else {
            slot.content.join(", ")
        };
        let (name, value) = props::name_and_control(rects.head);
        props::paint_label(cx, &slot.name, theme.foreground, name, 0.0);
        props::paint_label(cx, &content, theme.muted_foreground, value, 0.0);

        let accent = if slot.offers == 0 {
            theme.muted_foreground
        } else {
            INSTANCE_ACCENT
        };
        let label = if slot.has_preferred {
            labels.slot_add_preferred
        } else {
            labels.slot_add
        };
        let listed = slot.offers > 1;
        paint_button(cx, theme, rects.add, Icon::Plus, label, accent, listed);
        if let Some(reset) = rects.reset {
            paint_button(
                cx,
                theme,
                reset,
                Icon::Undo,
                labels.slot_reset,
                theme.foreground,
                false,
            );
        }
    }
}

/// A full-width button; `listed` ends it with the arrow of a list.
fn paint_button(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    icon: Icon,
    label: &str,
    color: crate::Color,
    listed: bool,
) {
    cx.backend
        .fill_round_rect(rect, input_radius(), theme.muted);
    cx.backend
        .stroke_round_rect(rect, input_radius(), theme.border, 1.0);
    let icon_y = rect.origin.y + (rect.size.y - CREATE_COMPONENT_ICON) / 2.0;
    let left = Point2D::new(rect.origin.x + 12.0, icon_y);
    draw_icon(cx.backend, icon, left, CREATE_COMPONENT_ICON, color, 1.3);
    let mut text = rect;
    if listed {
        text.size.x -= CREATE_COMPONENT_ICON + 8.0;
        draw_icon(
            cx.backend,
            Icon::ChevronDown,
            Point2D::new(
                rect.origin.x + rect.size.x - CREATE_COMPONENT_ICON - 8.0,
                icon_y,
            ),
            CREATE_COMPONENT_ICON,
            theme.muted_foreground,
            1.3,
        );
    }
    props::paint_label(cx, label, color, text, 36.0);
}
