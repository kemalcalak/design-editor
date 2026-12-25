//! Component-instance controls in the property panel.
//!
//! A canonical `Ref` already stores its component target in `ref`.
//! This module exposes that field as an inline Swap list and keeps
//! paint, hit-test, and section-height geometry on one row model.
//!
//! An instance's first row is the component's name, which opens the list,
//! then Go to component and Detach (#402).

use crate::theme::Theme;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel_action::PropertyPanelAction;
use crate::widgets::property_panel_component_props::prop_row_step;
use crate::widgets::property_panel_field as field;
use crate::widgets::property_panel_inputs::{
    input_radius, pad_x, paint_icon_button, INSTANCE_ACCENT,
};
use crate::widgets::property_panel_sections::PropertyLabels;
use crate::widgets::property_panel_visibility::ComponentButtonState;
use crate::widgets::PaintCx;
use crate::{Color, Point2D, Rect};

pub use de_editor_core::ComponentOption as InstanceComponentOption;

/// Between the component's name and the buttons beside it.
const BUTTON_GAP: f32 = 2.0;
const ICON: f32 = 13.0;

/// Rows this block lays out above the variant rows.
pub(crate) fn row_count(state: ComponentButtonState) -> usize {
    match state {
        ComponentButtonState::Create | ComponentButtonState::BindProperty => 0,
        ComponentButtonState::DetachComponent | ComponentButtonState::InstanceOverride => 1,
        ComponentButtonState::Instance {
            component_count,
            picker_open,
        } => 1 + if picker_open { component_count } else { 0 },
    }
}

#[derive(Debug)]
pub(crate) struct InstanceBlockRects {
    /// The component's name; opens the list while there is another to pick.
    pub name: Rect,
    pub go_to_component: Rect,
    pub detach_instance: Rect,
    first_option: Rect,
    option_count: usize,
}

impl InstanceBlockRects {
    pub(crate) fn option_rect(&self, index: usize) -> Option<Rect> {
        if index >= self.option_count {
            return None;
        }
        let mut rect = self.first_option;
        rect.origin.y += index as f32 * prop_row_step();
        Some(rect)
    }

    fn visible_option_range(&self, top: f32, bottom: f32) -> std::ops::Range<usize> {
        let first = self.first_option.origin.y;
        let step = prop_row_step();
        if bottom <= first || top >= first + self.option_count as f32 * step {
            return 0..0;
        }
        // Include at most one row straddling either clip edge. The backend
        // clip remains authoritative, while the loop stays viewport-sized.
        let start = (((top - first) / step).floor() as isize).max(0) as usize;
        let end = (((bottom - first) / step).ceil() as isize + 1).max(0) as usize;
        start.min(self.option_count)..end.min(self.option_count)
    }
}

fn row_rect(x: f32, y: f32, width: f32) -> Rect {
    let height = crate::widgets::property_panel_inputs::create_component_btn_h();
    Rect::xywh(x + pad_x(), y, width - pad_x() * 2.0, height)
}

/// Geometry shared by paint and hit testing, for rows starting at `y`.
/// `None` unless the selection is an instance.
pub(crate) fn block_rects(
    x: f32,
    y: f32,
    width: f32,
    state: ComponentButtonState,
) -> Option<InstanceBlockRects> {
    let ComponentButtonState::Instance {
        component_count,
        picker_open,
    } = state
    else {
        return None;
    };
    let row = row_rect(x, y, width);
    let side = row.size.y;
    let right = row.origin.x + row.size.x;
    let detach_x = right - side;
    let go_x = detach_x - BUTTON_GAP - side;
    let name_w = (go_x - BUTTON_GAP - row.origin.x).max(0.0);
    Some(InstanceBlockRects {
        name: Rect::xywh(row.origin.x, y, name_w, side),
        go_to_component: Rect::xywh(go_x, y, side, side),
        detach_instance: Rect::xywh(detach_x, y, side, side),
        first_option: row_rect(x, y + prop_row_step(), width),
        option_count: if picker_open { component_count } else { 0 },
    })
}

pub(crate) fn action_rects(
    x: f32,
    y: f32,
    width: f32,
    state: ComponentButtonState,
) -> Vec<(PropertyPanelAction, Rect)> {
    let primary = row_rect(x, y, width);
    match state {
        // Hit-tested on the pinned header (`create_component_rect`).
        ComponentButtonState::Create | ComponentButtonState::BindProperty => Vec::new(),
        ComponentButtonState::DetachComponent => {
            vec![(PropertyPanelAction::DetachComponent, primary)]
        }
        ComponentButtonState::InstanceOverride => {
            vec![(PropertyPanelAction::ResetInstanceOverride, primary)]
        }
        ComponentButtonState::Instance {
            component_count, ..
        } => {
            let Some(rows) = block_rects(x, y, width, state) else {
                return Vec::new();
            };
            let mut actions = Vec::with_capacity(3);
            if component_count > 0 {
                let swap = PropertyPanelAction::ToggleInstanceComponentPicker;
                actions.push((swap, rows.name));
            }
            actions.push((PropertyPanelAction::GoToComponent, rows.go_to_component));
            actions.push((PropertyPanelAction::DetachInstance, rows.detach_instance));
            actions
        }
    }
}

pub(crate) fn option_index_at(
    x: f32,
    y: f32,
    width: f32,
    state: ComponentButtonState,
    point: Point2D,
) -> Option<usize> {
    let rows = block_rects(x, y, width, state)?;
    let relative_y = point.y - rows.first_option.origin.y;
    if relative_y < 0.0 {
        return None;
    }
    let index = (relative_y / prop_row_step()).floor() as usize;
    rows.option_rect(index)
        .filter(|rect| rect.contains(point))
        .map(|_| index)
}

/// Paint the rows starting at `y`. `current` is the component's name.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    labels: &PropertyLabels,
    state: ComponentButtonState,
    options: &[InstanceComponentOption],
    current_target: Option<&str>,
    current: &str,
    visible_top: f32,
    visible_bottom: f32,
    x: f32,
    y: f32,
    width: f32,
) {
    let (label, icon) = match state {
        // Create component is a header icon since #83 — no row.
        ComponentButtonState::Create | ComponentButtonState::BindProperty => return,
        ComponentButtonState::DetachComponent => (labels.detach_component, Icon::Unlink),
        ComponentButtonState::InstanceOverride => (labels.reset_override, Icon::Undo),
        ComponentButtonState::Instance { .. } => (current, Icon::Component),
    };
    let Some(rows) = block_rects(x, y, width, state) else {
        paint_row(cx, theme, row_rect(x, y, width), label, icon, true, None);
        return;
    };
    let swappable = matches!(state, ComponentButtonState::Instance { component_count, .. } if component_count > 0);
    let trailing = swappable.then_some(Icon::ChevronsUpDown);
    paint_row(cx, theme, rows.name, label, icon, true, trailing);
    let color = theme.muted_foreground;
    paint_icon_button(cx, rows.go_to_component, Icon::LocateFixed, 14.0, color);
    paint_icon_button(cx, rows.detach_instance, Icon::Unlink, 14.0, color);
    for index in rows.visible_option_range(visible_top, visible_bottom) {
        let (Some(rect), Some(option)) = (rows.option_rect(index), options.get(index)) else {
            break;
        };
        let active = current_target == Some(option.id.as_str());
        let icon = if active { Icon::Check } else { Icon::Component };
        paint_row(cx, theme, rect, &option.name, icon, active, None);
    }
}

/// The wash behind a component-coloured button.
fn accent_fill(theme: &Theme) -> Color {
    let alpha = if theme.background.r > 0.5 { 0.12 } else { 0.18 };
    INSTANCE_ACCENT.with_alpha(alpha)
}

/// The component colour as text: darker on a light panel, where the accent
/// alone is too pale to read.
pub(crate) fn accent_text(theme: &Theme) -> Color {
    if theme.background.r > 0.5 {
        Color {
            r: 0x5B as f32 / 255.0,
            g: 0x3F as f32 / 255.0,
            b: 0xC4 as f32 / 255.0,
            a: 1.0,
        }
    } else {
        Color {
            r: 0xB3 as f32 / 255.0,
            g: 0xA2 as f32 / 255.0,
            b: 1.0,
            a: 1.0,
        }
    }
}

/// A full-width button of the component sections; `accent` in the component
/// colour, else quiet.
pub(crate) fn paint_row(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    label: &str,
    icon: Icon,
    accent: bool,
    trailing: Option<Icon>,
) {
    let m = crate::widgets::chrome_density::metrics();
    let (fill, color, weight) = if accent {
        (accent_fill(theme), accent_text(theme), 700)
    } else {
        (theme.muted, theme.foreground, 600)
    };
    cx.backend.fill_round_rect(rect, input_radius(), fill);
    let left = rect.origin.x + m.input_pad;
    let at = |x: f32, size: f32| Point2D::new(x, rect.origin.y + (rect.size.y - size) / 2.0);
    draw_icon(cx.backend, icon, at(left, ICON), ICON, color, 1.4);
    let mut right = rect.origin.x + rect.size.x - m.input_pad;
    if let Some(icon) = trailing {
        right -= 12.0;
        draw_icon(cx.backend, icon, at(right, 12.0), 12.0, color, 1.4);
        right -= m.input_label_gap;
    }
    let text_x = left + ICON + m.input_label_gap;
    let text = Rect::xywh(
        text_x,
        rect.origin.y,
        (right - text_x).max(0.0),
        rect.size.y,
    );
    field::paint_in(cx, label, text, field::VALUE_SIZE, weight, color);
}
