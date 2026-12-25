//! Geometry helpers shared by the agent-settings panel paint and hit-test paths.

use crate::widgets::agent_settings_i18n::t as t_settings;
use crate::widgets::agent_settings_panel::{
    nav_item_h, CONTENT_BOTTOM_PAD, HEADER_HEIGHT, NAV_ITEM_GAP, NAV_TITLE_H, NAV_W, PAD,
};
use crate::{Point2D, Rect};
use de_editor_core::agent_settings::AgentSettingsTab;
use de_editor_core::editor_ui_state::EditorUiState;

pub(super) fn tab_i18n_label(ui: &EditorUiState, tab: AgentSettingsTab) -> &'static str {
    match tab {
        AgentSettingsTab::General => t_settings(ui, "settings.tab.general"),
        AgentSettingsTab::Agents => t_settings(ui, "settings.tab.agents"),
        AgentSettingsTab::Mcp => t_settings(ui, "settings.tab.mcp"),
        AgentSettingsTab::Images => t_settings(ui, "settings.tab.images"),
        AgentSettingsTab::Fonts => t_settings(ui, "settings.tab.fonts"),
        AgentSettingsTab::Shortcuts => t_settings(ui, "settings.tab.shortcuts"),
    }
}

pub(super) fn content_rect(panel: Rect) -> Rect {
    let x = panel.origin.x + NAV_W + PAD;
    Rect {
        origin: Point2D::new(x, panel.origin.y + HEADER_HEIGHT),
        size: Point2D::new(
            (panel.size.x - NAV_W - PAD * 2.0).max(0.0),
            panel.size.y - HEADER_HEIGHT - CONTENT_BOTTOM_PAD,
        ),
    }
}

/// Paint-only clip for the scrollable body: one pixel wider than the column
/// on each side, for the outer half of a focus ring.
pub(super) fn content_paint_clip_rect(panel: Rect) -> Rect {
    let content = content_rect(panel);
    Rect {
        origin: Point2D::new(content.origin.x - 1.0, content.origin.y),
        size: Point2D::new(content.size.x + 2.0, content.size.y),
    }
}

/// One row of the sidebar, under the "Settings" title.
pub(super) fn nav_item_rect(panel: Rect, i: usize) -> Rect {
    let h = nav_item_h();
    Rect::xywh(
        panel.origin.x + 10.0,
        panel.origin.y + NAV_TITLE_H + i as f32 * (h + NAV_ITEM_GAP),
        NAV_W - 20.0,
        h,
    )
}

/// The page title's band, up to the close button.
pub(super) fn page_title_rect(panel: Rect) -> Rect {
    Rect::xywh(
        panel.origin.x + NAV_W + PAD,
        panel.origin.y + 16.0,
        (close_rect(panel).origin.x - 12.0 - panel.origin.x - NAV_W - PAD).max(0.0),
        24.0,
    )
}

pub(super) fn close_rect(panel: Rect) -> Rect {
    let s = 28.0;
    Rect::xywh(
        panel.origin.x + panel.size.x - 20.0 - s,
        panel.origin.y + 14.0,
        s,
        s,
    )
}
