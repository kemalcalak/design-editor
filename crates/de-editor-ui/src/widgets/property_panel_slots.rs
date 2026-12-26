//! The Slots section of an instance (#376).
//!
//! Each slot of its component is a title with "Reset to default" (while the
//! instance has content of its own) and an add button (a list to pick from
//! when there are several components), over what the slot holds.
//!
//! [`SlotRowsLayout`] is the copyable shape the layout walkers share with
//! paint, so rows and hit rects cannot drift apart.

use de_editor_core::component_props::PanelSlotRow;
use de_editor_core::interaction_edit::InteractionMenuTarget;

use crate::theme::Theme;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel_action::PropertyPanelAction;
use crate::widgets::property_panel_field as field;
use crate::widgets::property_panel_inputs::{
    input_height, input_radius, pad_x, paint_icon_button, SECTION_BUTTON,
};
use crate::widgets::property_panel_instance::accent_text;
use crate::widgets::property_panel_sections::PropertyLabels;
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

/// Most of a slot's content listed; the last row then counts the rest.
pub const MAX_SLOT_ITEMS: usize = 8;
/// Between a slot's title, its items, and two slots.
const ITEM_GAP: f32 = 4.0;
const SLOT_GAP: f32 = 10.0;

/// The rows' shape, without their text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SlotRowsLayout {
    count: u8,
    /// Slots with content of their own: they have a reset button.
    filled: u16,
    /// Slots with something to add.
    addable: u16,
    /// Slots whose add button opens a list.
    listed: u16,
    /// Content rows of each slot, at least the one that says there is none.
    items: [u8; MAX_SLOT_ROWS],
}

/// One slot's rects.
struct SlotRects {
    title: Rect,
    add: Rect,
    reset: Rect,
    first_item: Rect,
}

impl SlotRowsLayout {
    pub const EMPTY: Self = Self {
        count: 0,
        filled: 0,
        addable: 0,
        listed: 0,
        items: [0; MAX_SLOT_ROWS],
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
            let own = if slot.filled { slot.content.len() } else { 0 };
            layout.items[index] = own.clamp(1, MAX_SLOT_ITEMS) as u8;
        }
        layout
    }

    fn slot_height(&self, index: usize) -> f32 {
        SECTION_BUTTON + self.items[index] as f32 * (ITEM_GAP + input_height())
    }

    /// Height of the rows, without the section around them.
    pub fn height(&self) -> f32 {
        let count = self.count as usize;
        let slots: f32 = (0..count).map(|index| self.slot_height(index)).sum();
        slots + count.saturating_sub(1) as f32 * SLOT_GAP
    }

    fn rects(&self, x: f32, top: f32, width: f32) -> impl Iterator<Item = SlotRects> + '_ {
        let left = x + pad_x();
        let usable = width - pad_x() * 2.0;
        let mut y = top;
        (0..self.count as usize).map(move |index| {
            let at = y;
            y += self.slot_height(index) + SLOT_GAP;
            let button = |slot: f32| {
                let x = left + usable - SECTION_BUTTON - slot * (SECTION_BUTTON + 2.0);
                Rect::xywh(x, at, SECTION_BUTTON, SECTION_BUTTON)
            };
            let reset = button(1.0);
            SlotRects {
                title: Rect::xywh(left, at, reset.origin.x - left, SECTION_BUTTON),
                add: button(0.0),
                reset,
                first_item: Rect::xywh(
                    left,
                    at + SECTION_BUTTON + ITEM_GAP,
                    usable,
                    input_height(),
                ),
            }
        })
    }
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
    for (slot, rects) in layout.rects(x, top, width).enumerate() {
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
        if layout.filled & bit != 0 {
            let reset = PropertyPanelAction::Slot(SlotAction::Reset { slot });
            out.push((reset, rects.reset));
        }
    }
    out
}

/// What the add button of `slot` does, for its tooltip.
pub(crate) fn add_label(labels: &PropertyLabels, slot: &PanelSlotRow) -> &'static str {
    if slot.has_preferred {
        labels.slot_add_preferred
    } else {
        labels.slot_add
    }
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
        let quiet = theme.muted_foreground;
        field::paint_in(cx, &slot.name, rects.title, 12.0, 500, quiet);
        if slot.filled {
            paint_icon_button(cx, rects.reset, Icon::Undo, 13.0, quiet);
        }
        if slot.offers > 0 {
            paint_icon_button(cx, rects.add, Icon::Plus, 13.0, quiet);
        }
        let mut item = rects.first_item;
        if !slot.filled {
            paint_empty(cx, theme, item, labels.slot_default);
            continue;
        }
        if slot.content.is_empty() {
            paint_empty(cx, theme, item, labels.slot_empty);
            continue;
        }
        let all = slot.content.len();
        for (index, name) in slot.content.iter().take(MAX_SLOT_ITEMS).enumerate() {
            if all > MAX_SLOT_ITEMS && index + 1 == MAX_SLOT_ITEMS {
                paint_empty(cx, theme, item, &format!("+{}", all - index));
                break;
            }
            paint_item(cx, theme, item, name);
            item.origin.y += ITEM_GAP + input_height();
        }
    }
}

/// One node a slot holds.
fn paint_item(cx: &mut PaintCx<'_>, theme: &Theme, rect: Rect, name: &str) {
    let m = crate::widgets::chrome_density::metrics();
    field::paint_frame(cx, theme, rect, false);
    let left = rect.origin.x + m.input_pad;
    let at = Point2D::new(left, rect.origin.y + (rect.size.y - 12.0) / 2.0);
    let color = accent_text(theme);
    draw_icon(cx.backend, Icon::Component, at, 12.0, color, 1.4);
    let x = left + 12.0 + 7.0;
    let right = rect.origin.x + rect.size.x - m.input_pad;
    let text = Rect::xywh(x, rect.origin.y, (right - x).max(0.0), rect.size.y);
    field::paint_in(cx, name, text, 12.0, 600, theme.foreground);
}

/// A dashed row where the instance has nothing of its own.
fn paint_empty(cx: &mut PaintCx<'_>, theme: &Theme, rect: Rect, label: &str) {
    let m = crate::widgets::chrome_density::metrics();
    let line = Rect::xywh(
        rect.origin.x + 0.5,
        rect.origin.y + 0.5,
        rect.size.x - 1.0,
        rect.size.y - 1.0,
    );
    let dashed = crate::layout_scene::StrokeStyle {
        dash: jian_widgets::StrokeDash::new(&[3.0, 3.0], 0.0),
        ..Default::default()
    };
    cx.backend.set_stroke_style(dashed);
    cx.backend
        .stroke_round_rect(line, input_radius(), theme.muted_subtle, 1.0);
    cx.backend.set_stroke_style(Default::default());
    let text = Rect::xywh(
        rect.origin.x + m.input_pad,
        rect.origin.y,
        rect.size.x - m.input_pad * 2.0,
        rect.size.y,
    );
    field::paint_in(cx, label, text, 12.0, 500, theme.muted_subtle);
}
