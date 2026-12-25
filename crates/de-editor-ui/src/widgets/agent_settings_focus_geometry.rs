//! Focused Settings input geometry.
//!
//! These are unscrolled document-space rects. Hosts use them to place the
//! caret in the active field without duplicating the form geometry owned by
//! the shared UI widgets.

use crate::widgets::agent_settings_images;
use crate::Rect;
use de_editor_core::agent_settings::{AgentSettings, AgentSettingsTab, SettingsFocus};

pub(super) fn focused_input_rect(
    content: Rect,
    settings: &AgentSettings,
    active_tab: AgentSettingsTab,
) -> Option<Rect> {
    match (active_tab, settings.focus?) {
        (AgentSettingsTab::General, SettingsFocus::Nudge { large }) => Some(
            crate::widgets::agent_settings_general::nudge_rect(content, large),
        ),
        (AgentSettingsTab::Mcp, SettingsFocus::McpPort) => {
            Some(crate::widgets::agent_settings_mcp::port_field_rect(content))
        }
        (AgentSettingsTab::Images, focus) => {
            agent_settings_images::focused_input_rect_for_ui(content, settings, focus)
        }
        // The Agents tab resolves through `AgentsTab::focused_input_rect`.
        _ => None,
    }
}
