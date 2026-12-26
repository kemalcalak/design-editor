//! The Position section (#402): X | Y, then the rotation beside flip
//! horizontal, flip vertical and lock. Path operations (#388) sit at the
//! right of the title row.
//!
//! [`rects`] is the one layout paint, the input walker and the action
//! walker read.

use de_editor_core::{FlipAxis, PropertyFocus};

use crate::theme::Theme;
use crate::widgets::icons::Icon;
use crate::widgets::property_panel::NodeSnapshot;
use crate::widgets::property_panel_action::PropertyPanelAction;
use crate::widgets::property_panel_field::{Field, Lead};
use crate::widgets::property_panel_inputs::{
    column_gap, field_box, field_row_gap, field_row_height, input_height, pad_x, paint_icon_button,
    paint_section_divider, paint_section_label, row_columns, section_bottom, section_gap,
    section_header_height,
};
use crate::widgets::property_panel_sections::{EditContext, PropertyLabels};
use crate::widgets::PaintCx;
use crate::Rect;

/// Buttons beside the rotation.
const BUTTONS: usize = 3;
/// Between two of them.
const BUTTON_GAP: f32 = 7.5;

struct PositionRects {
    x: Rect,
    y: Rect,
    rotation: Rect,
    /// Flip horizontal, flip vertical, lock.
    buttons: [Rect; BUTTONS],
}

/// The section's controls, for the section whose top is `top`.
fn rects(x: f32, top: f32, width: f32) -> PositionRects {
    let first = top + section_header_height();
    let [x_rect, y_rect] = row_columns(x, first, width).map(field_box);
    let row_y = first + field_row_height() + field_row_gap();
    let side = input_height();
    let group = side * BUTTONS as f32 + BUTTON_GAP * (BUTTONS - 1) as f32;
    let left = x + pad_x();
    let right = x + width - pad_x();
    let rotation_w = (right - left - group - column_gap()).max(0.0);
    PositionRects {
        x: x_rect,
        y: y_rect,
        rotation: Rect::xywh(left, row_y, rotation_w, side),
        buttons: std::array::from_fn(|i| {
            Rect::xywh(
                right - group + i as f32 * (side + BUTTON_GAP),
                row_y,
                side,
                side,
            )
        }),
    }
}

/// Full height, up to the next section's top.
pub(crate) fn section_height() -> f32 {
    section_header_height()
        + field_row_height()
        + field_row_gap()
        + input_height()
        + section_bottom()
        + section_gap()
}

pub(crate) fn push_input_rects(out: &mut Vec<(PropertyFocus, Rect)>, x: f32, top: f32, width: f32) {
    let r = rects(x, top, width);
    out.push((PropertyFocus::PositionX, r.x));
    out.push((PropertyFocus::PositionY, r.y));
    out.push((PropertyFocus::Rotation, r.rotation));
}

pub(crate) fn push_action_rects(
    out: &mut Vec<(PropertyPanelAction, Rect)>,
    x: f32,
    top: f32,
    width: f32,
) {
    let [flip_h, flip_v, lock] = rects(x, top, width).buttons;
    out.push((
        PropertyPanelAction::FlipSelection(FlipAxis::Horizontal),
        flip_h,
    ));
    out.push((
        PropertyPanelAction::FlipSelection(FlipAxis::Vertical),
        flip_v,
    ));
    out.push((PropertyPanelAction::ToggleNodeLock, lock));
}

/// Paint the section; `buttons` is off for a multi-selection, whose panel
/// presses do nothing (Shift+H / Shift+V still flip it).
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    edit: &EditContext<'_>,
    labels: &PropertyLabels,
    buttons: bool,
    x: f32,
    top: f32,
    width: f32,
) -> f32 {
    paint_section_label(cx, theme, labels.position, x, top, width);
    let r = rects(x, top, width);
    for (focus, rect, label, value) in [
        (PropertyFocus::PositionX, r.x, "X", snapshot.x),
        (PropertyFocus::PositionY, r.y, "Y", snapshot.y),
    ] {
        edit.paint_number(cx, theme, focus, rect, label, &value.to_string(), None);
    }
    let rotation = Field {
        rect: r.rotation,
        lead: Lead::Glyph(Icon::RotateCw),
        value: &(snapshot.rotation_deg.round() as i32).to_string(),
        unit: Some("°"),
        tail: 0.0,
    };
    edit.paint(cx, theme, PropertyFocus::Rotation, rotation);
    if buttons {
        paint_buttons(cx, theme, snapshot, r.buttons);
        crate::widgets::property_panel_path_ops::paint(
            cx,
            theme,
            &snapshot.path_ops,
            x,
            top,
            width,
        );
    }
    let bottom = top + section_height() - section_gap();
    paint_section_divider(cx, theme, x, bottom, width);
    bottom + section_gap()
}

fn paint_buttons(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    [flip_h, flip_v, lock]: [Rect; BUTTONS],
) {
    // Vector edit mode with points selected: the flip buttons set the point
    // type instead, Corner and Smooth (#387; the dispatch routes
    // `FlipSelection` there while points are selected).
    let (first, second) = match snapshot.vector_points {
        Some(smooth) => (
            (Icon::Square, smooth == Some(false)),
            (Icon::Circle, smooth == Some(true)),
        ),
        None => (
            (Icon::FlipHorizontal, snapshot.flip_x),
            (Icon::FlipVertical, snapshot.flip_y),
        ),
    };
    for ((icon, active), rect, size) in [
        (first, flip_h, 14.0),
        (second, flip_v, 14.0),
        ((Icon::Lock, snapshot.locked), lock, 13.0),
    ] {
        paint_toggle(cx, theme, rect, icon, size, active);
    }
}

/// An icon button that shows whether what it toggles is on.
pub(crate) fn paint_toggle(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    icon: Icon,
    size: f32,
    active: bool,
) {
    let color = if active {
        cx.backend.fill_round_rect(rect, 6.0, theme.muted);
        theme.foreground
    } else {
        theme.muted_foreground
    };
    paint_icon_button(cx, rect, icon, size, color);
}
