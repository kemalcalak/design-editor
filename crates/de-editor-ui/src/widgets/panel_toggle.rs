//! The control that opens and shuts the left panel (#86, #402).
//!
//! The tool rail's first button while the panel is shut; a plain icon
//! button at the end of the panel's tab row while it shows. Its rect comes
//! from `floating_panels::panel_toggle_rect` either way.

use de_editor_core::editor_ui_state::EditorUiState;
use de_editor_core::ChromeButton;

use crate::theme::Theme;
use crate::widgets::editor_state_ext::theme_for;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};

const RADIUS: f32 = 7.0;

pub struct PanelToggle {
    theme: Theme,
    /// It closes the panel it sits in; on the rail it opens it.
    in_card: bool,
    icon_size: f32,
    hovered: bool,
    pressed: bool,
}

impl PanelToggle {
    pub fn for_editor_ui(ui: &EditorUiState) -> Self {
        Self {
            theme: theme_for(ui),
            in_card: ui.panel_reveal() > 0.0,
            icon_size: ui.chrome_density.metrics().tool_icon_size,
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
        let icon = if self.in_card {
            Icon::PanelLeftClose
        } else {
            Icon::PanelLeft
        };
        if active {
            cx.backend.fill_round_rect(rect, RADIUS, theme.button_hover);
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
                rect.origin.x + (rect.size.x - self.icon_size) / 2.0,
                rect.origin.y + (rect.size.y - self.icon_size) / 2.0,
            ),
            self.icon_size,
            color,
            1.5,
        );
    }
}
