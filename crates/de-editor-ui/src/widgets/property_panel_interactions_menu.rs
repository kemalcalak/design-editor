//! The shared Interactions / Motion popover (#154). One popover serves
//! the header "+" (trigger list), each trigger row (Navigate to … /
//! Back / Remove) and each Motion row's property dropdown, so the hosts'
//! existing hit, hover and dismiss routing covers all of them.
//! `editor_ui.interaction_menu_target` says which list is showing.

use crate::theme::Theme;
use crate::widgets::property_panel::PropertyPanelAction;
use crate::widgets::property_panel_inputs::input_radius;
use crate::widgets::property_panel_interactions::{
    translate, InteractionMenuTarget, InteractionSummary, InteractionTrigger,
};
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout};
use de_editor_core::motion_edit::MotionProperty;
use de_editor_core::screen_marker_edit::ScreenMarkerEdit;
use de_editor_core::transition_edit::MotionEasing;

pub const INTERACTION_MENU_ROW_H: f32 = 30.0;
pub const INTERACTION_MENU_W: f32 = 200.0;

/// Hit-result for a click on the open popover.
#[derive(Debug, Clone, PartialEq)]
pub enum InteractionMenuHit {
    Row(PropertyPanelAction),
    Inside,
    Outside,
}

/// The "+" menu label of a trigger.
fn trigger_label(locale: de_editor_core::Locale, trigger: InteractionTrigger) -> &'static str {
    match trigger {
        InteractionTrigger::Tap => translate(locale, "interactions.onTap", "On tap"),
        InteractionTrigger::Hover => translate(locale, "interactions.onHover", "On hover"),
        InteractionTrigger::LongPress => {
            translate(locale, "interactions.onLongPress", "On long press")
        }
    }
}

/// Popover rows for `target`, in paint order.
/// - `AddTrigger`: the triggers not authored yet, "Animation", then
///   "Transition" while the node has none, then "Mark as screen" on an
///   unmarked top-level frame (#223).
/// - `Trigger(t)`: one "Navigate to <path>" row per screen on the page,
///   one "Scroll to <section>" row per section, "Open URL", "Back
///   (pop)", then — when `t` has an action — "Change to <trigger>" per
///   unauthored trigger and "Remove".
/// - `MotionProperty(i)`: every animatable property.
/// - `MotionTrigger(i)`: every motion trigger.
/// - `TransitionEasing`: every easing the panel names.
pub fn interaction_menu_rows(
    locale: de_editor_core::Locale,
    target: InteractionMenuTarget,
    screen_paths: &[String],
    summary: &InteractionSummary,
) -> Vec<(PropertyPanelAction, String)> {
    match target {
        InteractionMenuTarget::AddTrigger => {
            let mut rows: Vec<(PropertyPanelAction, String)> = summary
                .unauthored_triggers()
                .into_iter()
                .map(|trigger| {
                    (
                        PropertyPanelAction::PickInteractionTrigger(trigger),
                        trigger_label(locale, trigger).to_string(),
                    )
                })
                .collect();
            rows.push((
                PropertyPanelAction::AddAnimation,
                translate(locale, "interactions.addAnimation", "Animation").to_string(),
            ));
            if summary.transition.is_none() {
                rows.push((
                    PropertyPanelAction::AddTransition,
                    translate(locale, "interactions.transition", "Transition").to_string(),
                ));
            }
            if summary.can_be_screen && summary.screen.is_none() {
                rows.push((
                    PropertyPanelAction::EditScreenMarker(ScreenMarkerEdit::Mark),
                    translate(locale, "interactions.markScreen", "Mark as screen").to_string(),
                ));
            }
            rows
        }
        InteractionMenuTarget::Trigger(trigger) => {
            let navigate_to = translate(locale, "interactions.navigateTo", "Navigate to");
            let mut rows: Vec<(PropertyPanelAction, String)> = screen_paths
                .iter()
                .map(|path| {
                    (
                        PropertyPanelAction::SetInteractionNavigate {
                            trigger,
                            path: path.clone(),
                        },
                        format!("{navigate_to} {path}"),
                    )
                })
                .collect();
            let scroll_to = translate(locale, "interactions.scrollTo", "Scroll to");
            rows.extend(summary.sections.iter().map(|section| {
                (
                    PropertyPanelAction::SetInteractionScrollTo {
                        trigger,
                        target: section.id.clone(),
                    },
                    format!("{scroll_to} {}", section.name),
                )
            }));
            rows.push((
                PropertyPanelAction::SetInteractionOpenUrl(trigger),
                translate(locale, "interactions.openUrl", "Open URL").to_string(),
            ));
            rows.push((
                PropertyPanelAction::SetInteractionPop(trigger),
                translate(locale, "interactions.back", "Back (pop)").to_string(),
            ));
            // Overlays (#372): the frame list follows a pick.
            if !summary.overlay_targets.is_empty() {
                rows.push((
                    PropertyPanelAction::PickOverlayTarget {
                        trigger,
                        swap: false,
                    },
                    format!(
                        "{}…",
                        translate(locale, "interactions.openOverlay", "Open overlay")
                    ),
                ));
                rows.push((
                    PropertyPanelAction::PickOverlayTarget {
                        trigger,
                        swap: true,
                    },
                    format!(
                        "{}…",
                        translate(locale, "interactions.swapOverlay", "Swap overlay")
                    ),
                ));
            }
            rows.push((
                PropertyPanelAction::SetInteractionCloseOverlay(trigger),
                translate(locale, "interactions.closeOverlay", "Close overlay").to_string(),
            ));
            if !summary.actions(trigger).is_empty() {
                let change_to = translate(locale, "interactions.changeTo", "Change to");
                rows.extend(summary.unauthored_triggers().into_iter().map(|to| {
                    (
                        PropertyPanelAction::MoveInteraction { from: trigger, to },
                        format!("{change_to} {}", trigger_label(locale, to)),
                    )
                }));
                rows.push((
                    PropertyPanelAction::RemoveInteraction(trigger),
                    translate(locale, "interactions.remove", "Remove").to_string(),
                ));
            }
            rows
        }
        InteractionMenuTarget::MotionProperty(index) => MotionProperty::ALL
            .into_iter()
            .map(|property| {
                (
                    PropertyPanelAction::SetAnimationProperty { index, property },
                    crate::widgets::property_panel_motion::property_label(locale, property)
                        .to_string(),
                )
            })
            .collect(),
        InteractionMenuTarget::MotionTrigger(index) => {
            crate::widgets::property_panel_motion::MOTION_TRIGGERS
                .into_iter()
                .map(|trigger| {
                    (
                        PropertyPanelAction::SetAnimationTrigger { index, trigger },
                        crate::widgets::property_panel_motion::trigger_label(locale, trigger)
                            .to_string(),
                    )
                })
                .collect()
        }
        // Served by the panel itself from its variant rows (#368), slot
        // rows (#376) and Stroke end rows (#389).
        InteractionMenuTarget::VariantAxis(_)
        | InteractionMenuTarget::SlotContent { .. }
        | InteractionMenuTarget::StrokeEnd { .. }
        | InteractionMenuTarget::Sizing { .. }
        | InteractionMenuTarget::StrokeProfile => Vec::new(),
        InteractionMenuTarget::OverlayTarget { trigger, swap } => {
            crate::widgets::property_panel_interactions_overlay::overlay_target_menu_rows(
                summary, trigger, swap,
            )
        }
        InteractionMenuTarget::TransitionEasing => MotionEasing::ALL
            .into_iter()
            .map(|easing| {
                (
                    PropertyPanelAction::SetTransitionEasing(easing),
                    crate::widgets::property_panel_motion::easing_label(locale, Some(easing))
                        .to_string(),
                )
            })
            .collect(),
    }
}

/// Anchors at most this wide are the header "+" (right edge of the
/// panel): the popover right-aligns to them. Wider ones are rows or the
/// Motion property dropdown (left edge): it left-aligns, so it never
/// hangs off the panel's left side.
pub(crate) const NARROW_ANCHOR_W: f32 = 40.0;

/// The visible part of the panel the popover must stay inside: the
/// scrolling section viewport below the pinned header (the same bounds the
/// fill-type picker uses).
pub fn interaction_menu_viewport(panel_rect: Rect) -> Rect {
    crate::widgets::property_panel_fill::fill_type_picker_viewport(panel_rect)
}

/// The popover rect for `anchor`, kept inside `viewport` (#190): below the
/// anchor when it fits, else above it, else pinned to the viewport's
/// bottom edge (a list taller than either side).
pub fn interaction_menu_rect(anchor: Rect, row_count: usize, viewport: Rect) -> Rect {
    let h = row_count as f32 * INTERACTION_MENU_ROW_H + 8.0;
    let x = if anchor.size.x <= NARROW_ANCHOR_W {
        anchor.origin.x + anchor.size.x - INTERACTION_MENU_W
    } else {
        // The panel can be dragged narrower than the list needs beside a
        // field in its right half.
        let right = viewport.origin.x + viewport.size.x - INTERACTION_MENU_W;
        anchor.origin.x.min(right).max(viewport.origin.x)
    };
    let top = viewport.origin.y;
    let bottom = viewport.origin.y + viewport.size.y;
    let below = anchor.origin.y + anchor.size.y;
    let above = anchor.origin.y - h;
    let y = if below + h <= bottom {
        below
    } else if above >= top {
        above
    } else {
        (bottom - h).max(top)
    };
    Rect {
        origin: Point2D::new(x, y),
        size: Point2D::new(INTERACTION_MENU_W, h),
    }
}

/// `(action, row_rect)` for each popover row, given the popover rect.
pub fn interaction_menu_row_rects(
    menu: Rect,
    rows: &[(PropertyPanelAction, String)],
) -> Vec<(PropertyPanelAction, Rect)> {
    rows.iter()
        .enumerate()
        .map(|(i, (action, _))| {
            let ry = menu.origin.y + 4.0 + i as f32 * INTERACTION_MENU_ROW_H;
            (
                action.clone(),
                Rect {
                    origin: Point2D::new(menu.origin.x, ry),
                    size: Point2D::new(menu.size.x, INTERACTION_MENU_ROW_H),
                },
            )
        })
        .collect()
}

/// Paint the popover anchored to `anchor`, inside `viewport` (see
/// [`interaction_menu_rect`]). `hover` highlights the row under the
/// cursor, like the Effects add-menu.
pub fn paint_interaction_menu(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    anchor: Rect,
    viewport: Rect,
    rows: &[(PropertyPanelAction, String)],
    hover: Option<usize>,
) {
    let menu = interaction_menu_rect(anchor, rows.len(), viewport);
    cx.backend
        .fill_round_rect(menu, input_radius(), theme.popover);
    cx.backend
        .stroke_round_rect(menu, input_radius(), theme.border, 1.0);
    for (i, (_, label)) in rows.iter().enumerate() {
        let ry = menu.origin.y + 4.0 + i as f32 * INTERACTION_MENU_ROW_H;
        if hover == Some(i) {
            let row = Rect {
                origin: Point2D::new(menu.origin.x + 4.0, ry),
                size: Point2D::new(menu.size.x - 8.0, INTERACTION_MENU_ROW_H),
            };
            cx.backend.fill_round_rect(row, 6.0, theme.muted);
        }
        let label =
            crate::widgets::text_metrics::fit_chrome(cx.backend, label, menu.size.x - 24.0, 12.0);
        let text = TextLayout::single_run(
            &label,
            crate::widgets::text_metrics::CHROME_FONT_FAMILY,
            12.0,
            theme.foreground.to_jian(),
            Point2D::new(0.0, 0.0),
        );
        cx.backend.draw_text(
            &text,
            Point2D::new(
                menu.origin.x + 12.0,
                ry + INTERACTION_MENU_ROW_H / 2.0 + 4.0,
            ),
        );
    }
}
