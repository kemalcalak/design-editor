//! Shell geometry of the Settings window.
//!
//! Paint, hit-testing, scrolling, and host-facing viewport queries all resolve
//! this value instead of independently rebuilding the shell layout.

use crate::widgets::agent_settings_panel_geometry::{
    close_rect, content_paint_clip_rect, content_rect, nav_item_rect,
};
use crate::Rect;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AgentSettingsLayout {
    pub surface: Rect,
    /// The sidebar's "Settings" title band.
    pub header: Rect,
    pub navigation: Rect,
    pub content: Rect,
    pub close_target: Rect,
}

impl AgentSettingsLayout {
    pub(super) fn resolve(panel: Rect, tab_count: usize) -> Self {
        let first = nav_item_rect(panel, 0);
        let last = nav_item_rect(panel, tab_count.max(1) - 1);
        Self {
            surface: panel,
            header: Rect::xywh(
                panel.origin.x,
                panel.origin.y,
                super::NAV_W,
                super::NAV_TITLE_H,
            ),
            navigation: Rect::xywh(
                first.origin.x,
                first.origin.y,
                first.size.x,
                last.origin.y + last.size.y - first.origin.y,
            ),
            content: content_rect(panel),
            close_target: close_rect(panel),
        }
    }

    pub fn content_paint_clip(&self) -> Rect {
        content_paint_clip_rect(self.surface)
    }
}
