//! The control that opens and shuts the left panel (#86, #402).
//!
//! A square floating button above the tool rail while the panel is shut; a
//! plain icon button at the end of the panel's tab row while it shows. Its
//! rect comes from `floating_panels::panel_toggle_rect` either way.

use de_editor_core::editor_ui_state::EditorUiState;
use de_editor_core::ChromeButton;

use crate::theme::Theme;
use crate::widgets::editor_state_ext::theme_for;
use crate::widgets::floating_panels::CARD_RADIUS;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};

const ICON: f32 = 16.0;
/// Inset of the pressed / hover wash inside the floating square.
const WASH_INSET: f32 = 4.0;

pub struct PanelToggle {
    theme: Theme,
    /// Painted inside the open card, on the card's own ground.
    in_card: bool,
    hovered: bool,
    pressed: bool,
}

impl PanelToggle {
    pub fn for_editor_ui(ui: &EditorUiState) -> Self {
        Self {
            theme: theme_for(ui),
            in_card: ui.panel_reveal() > 0.0,
            hovered: ui.chrome_button_hover == Some(ChromeButton::TogglePanel),
            pressed: ui.pressed_button
                == Some(de_editor_core::ButtonPressTarget::Chrome(
                    ChromeButton::TogglePanel,
                )),
        }
    }

    pub fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        let theme = &self.theme;
        let active = self.hovered || self.pressed;
        let (icon, wash) = if self.in_card {
            (Icon::PanelLeftClose, rect)
        } else {
            cx.backend.fill_round_rect(rect, CARD_RADIUS, theme.card);
            cx.backend
                .stroke_round_rect(rect, CARD_RADIUS, theme.border, 1.0);
            let wash = Rect::xywh(
                rect.origin.x + WASH_INSET,
                rect.origin.y + WASH_INSET,
                rect.size.x - WASH_INSET * 2.0,
                rect.size.y - WASH_INSET * 2.0,
            );
            (Icon::PanelLeft, wash)
        };
        if active {
            cx.backend.fill_round_rect(wash, 8.0, theme.button_hover);
        }
        let color = if active {
            theme.foreground
        } else {
            theme.muted_foreground
        };
        draw_icon(
            cx.backend,
            icon,
            Point2D::new(
                rect.origin.x + (rect.size.x - ICON) / 2.0,
                rect.origin.y + (rect.size.y - ICON) / 2.0,
            ),
            ICON,
            color,
            1.5,
        );
    }
}
