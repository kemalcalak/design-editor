//! The menu behind the Layout title's sliders button (#402): how children
//! spread along the main axis, Wrap (a row only) and Clip content.

use crate::theme::Theme;
use crate::widgets::property_panel::{LayoutJustifyValue, NodeSnapshot, PropertyPanelAction};
use crate::widgets::property_panel_flex::{is_space, LayoutShape};
use crate::widgets::property_panel_inputs::pad_x;
use crate::widgets::property_panel_mode_popover::paint_radio_circle;
use crate::widgets::property_panel_sections::paint_check_row;
use crate::widgets::PaintCx;
use crate::Rect;
use de_editor_core::FlexLayout;

const MENU_W: f32 = 190.0;
const MENU_PAD: f32 = 6.0;
const ROW_H: f32 = 28.0;
const RADIO: f32 = 14.0;

/// A row. Its position here is the index the host keeps as the hovered row
/// (`layout_align_popover_hover`), whichever rows are on show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Packed,
    SpaceBetween,
    SpaceAround,
    Wrap,
    Clip,
}

const ROWS: [Row; 5] = [
    Row::Packed,
    Row::SpaceBetween,
    Row::SpaceAround,
    Row::Wrap,
    Row::Clip,
];

impl Row {
    fn shown(self, shape: LayoutShape) -> bool {
        match self {
            Row::Packed | Row::SpaceBetween | Row::SpaceAround => shape.arranges(),
            Row::Wrap => shape.arranges() && shape.mode == FlexLayout::Horizontal,
            Row::Clip => shape.clip,
        }
    }

    fn action(self) -> PropertyPanelAction {
        match self {
            Row::Packed => PropertyPanelAction::SetLayoutJustify(LayoutJustifyValue::Start),
            Row::SpaceBetween => {
                PropertyPanelAction::SetLayoutJustify(LayoutJustifyValue::SpaceBetween)
            }
            Row::SpaceAround => {
                PropertyPanelAction::SetLayoutJustify(LayoutJustifyValue::SpaceAround)
            }
            Row::Wrap => PropertyPanelAction::ToggleLayoutWrap,
            Row::Clip => PropertyPanelAction::ToggleSizeClipContent,
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            Row::Packed => "layout.packed",
            Row::SpaceBetween => "layout.spaceBetween",
            Row::SpaceAround => "layout.spaceAround",
            Row::Wrap => "layout.wrap",
            Row::Clip => "layout.clipContent",
        }
    }
}

/// True for every action the open menu owns (its button and its rows).
/// Hosts apply these instead of taking the press as an outside click that
/// closes the menu.
pub fn is_layout_align_popover_action(action: &PropertyPanelAction) -> bool {
    matches!(action, PropertyPanelAction::ToggleLayoutAlignPopover)
        || is_layout_align_popover_row(action)
}

/// True for the open menu's own rows, without the button that opens it.
pub fn is_layout_align_popover_row(action: &PropertyPanelAction) -> bool {
    layout_align_popover_hover_row(action).is_some()
}

/// The index of the row `action` belongs to, for the hover wash.
pub fn layout_align_popover_hover_row(action: &PropertyPanelAction) -> Option<usize> {
    ROWS.iter().position(|row| row.action() == *action)
}

fn rows(shape: LayoutShape) -> impl Iterator<Item = (usize, Row)> {
    ROWS.into_iter()
        .enumerate()
        .filter(move |(_, row)| row.shown(shape))
}

/// The menu's box, right-aligned under its button.
pub(crate) fn menu_rect(shape: LayoutShape, button: Rect, width: f32) -> Rect {
    let w = MENU_W.min(width - pad_x() * 2.0);
    Rect::xywh(
        button.origin.x + button.size.x - w,
        button.origin.y + button.size.y + 4.0,
        w,
        rows(shape).count() as f32 * ROW_H + MENU_PAD * 2.0,
    )
}

fn row_rect(menu: Rect, slot: usize) -> Rect {
    Rect::xywh(
        menu.origin.x + MENU_PAD,
        menu.origin.y + MENU_PAD + slot as f32 * ROW_H,
        menu.size.x - MENU_PAD * 2.0,
        ROW_H,
    )
}

pub(crate) fn push_action_rects(
    out: &mut Vec<(PropertyPanelAction, Rect)>,
    shape: LayoutShape,
    menu: Rect,
) {
    for (slot, (_, row)) in rows(shape).enumerate() {
        out.push((row.action(), row_rect(menu, slot)));
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    locale: de_editor_core::Locale,
    snapshot: &NodeSnapshot,
    shape: LayoutShape,
    hover: Option<usize>,
    menu: Rect,
) {
    cx.backend.fill_round_rect(menu, 8.0, theme.popover);
    cx.backend.stroke_round_rect(menu, 8.0, theme.border, 1.0);
    for (slot, (index, row)) in rows(shape).enumerate() {
        let rect = row_rect(menu, slot);
        if hover == Some(index) {
            cx.backend.fill_round_rect(rect, 6.0, theme.button_hover);
        }
        let label = de_i18n::translate(locale, row.label_key());
        let (x, w) = (rect.origin.x + 6.0, rect.size.x - 12.0);
        let checked = match row {
            Row::Wrap => snapshot.layout_grid.wrap,
            Row::Clip => snapshot.size_clip_content,
            choice => {
                // Packed covers start / centre / end; the grid shows which.
                let selected = match choice {
                    Row::SpaceBetween => shape.justify == LayoutJustifyValue::SpaceBetween,
                    Row::SpaceAround => shape.justify == LayoutJustifyValue::SpaceAround,
                    _ => !is_space(shape.justify),
                };
                let y = rect.origin.y + (rect.size.y - RADIO) / 2.0;
                paint_radio_circle(cx, theme, x + 1.0, y, RADIO, selected);
                let left = crate::widgets::property_panel_inputs::size_check_label_offset();
                let text = Rect::xywh(x + left, rect.origin.y, w - left, rect.size.y);
                crate::widgets::property_panel_field::paint_in(
                    cx,
                    label,
                    text,
                    12.0,
                    400,
                    theme.foreground,
                );
                continue;
            }
        };
        paint_check_row(cx, theme, x, rect.origin.y, w, label, checked, ROW_H);
    }
}
