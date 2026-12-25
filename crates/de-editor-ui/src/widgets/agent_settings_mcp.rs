//! MCP page of the Settings window (#22, #402).
//!
//! Top to bottom: the editor's own server (state and switch, endpoint,
//! port), the agents that can use this canvas (Set up / Remove and an
//! expandable manual snippet each, then the last client that connected),
//! and the servers the built-in agent can use
//! (`agent_settings_mcp_servers`). Set up flips the same `mcp_cli_enabled`
//! slot the Home "Connect an agent" popover does, and the desktop reconciles
//! the agent's config file after the event, so both surfaces stay one
//! switch.
//!
//! Geometry and hit-testing live here; painting is in
//! `agent_settings_mcp_paint.rs`.

use crate::widgets::agent_settings_controls::{
    button_width, number_rect, switch_rect, switch_target, CONTROL_H,
};
use crate::widgets::agent_settings_mcp_servers as servers;
use crate::widgets::agent_settings_metrics::CONTENT_TAIL_PAD;
use crate::widgets::agent_settings_rows::{
    group_title_rect, row_control_rect, row_height, RowLines, GROUP_TITLE_BLOCK_H,
};
use crate::widgets::label_widths::LabelWidths;
use crate::{Point2D, Rect};
use de_editor_core::agent_mcp_servers::AgentMcpAction;
use de_editor_core::agent_settings::{AgentSettings, McpCli};
use de_editor_core::home_mcp_setup::{home_mcp_manual_snippet, wrap_snippet};
use de_i18n::Locale;

#[path = "agent_settings_mcp_paint.rs"]
mod paint;
pub(super) use paint::{paint_mcp_tab, paint_state};

pub(super) const ENDPOINT_FONT: f32 = 11.5;
pub(super) const ENDPOINT_PAD: f32 = 10.0;
const ENDPOINT_LABEL_ROOM: f32 = 96.0;
/// Side of a copy button.
const COPY_BTN: f32 = CONTROL_H;
const COPY_GAP: f32 = 4.0;
/// Rows the collapsed list shows before "Show N more".
pub(super) const COLLAPSED_ROWS: usize = 6;
/// Where an agent's name starts, past its chevron.
pub(super) const AGENT_TEXT_X: f32 = 22.0;
pub(super) const SNIPPET_FONT: f32 = 11.0;
pub(super) const SNIPPET_LINE: f32 = 17.6;
pub(super) const SNIPPET_PAD: f32 = 12.0;
/// The config file's path over the snippet.
const PATH_H: f32 = 22.0;
/// Clear space under an open snippet.
const SNIPPET_GAP: f32 = 12.0;
/// Same span as Home's acknowledgement, so the two read alike.
pub(super) const COPY_FEEDBACK_MS: u64 = de_editor_core::HOME_COPIED_MS;

/// Build capability: the agent list writes MCP endpoints into external
/// CLI config files (`~/.claude.json` etc.) via the desktop MCP runtime.
/// The web host has no consumer — hide the list there instead of painting
/// controls that silently do nothing.
const CLI_INTEGRATIONS_PLATFORM: bool = !cfg!(target_arch = "wasm32");

/// Whether the agent list exists on this surface at all (the build
/// capability above).
pub(super) fn cli_integrations_visible() -> bool {
    CLI_INTEGRATIONS_PLATFORM
}

fn line_h() -> f32 {
    row_height(RowLines::One)
}

fn line(content: Rect, y: f32) -> Rect {
    Rect::xywh(content.origin.x, y, content.size.x, line_h())
}

fn bottom(rect: Rect) -> f32 {
    rect.origin.y + rect.size.y
}

pub(super) fn server_title_rect(content: Rect) -> Rect {
    group_title_rect(content, content.origin.y)
}

/// Row 0 the server and its switch, 1 its endpoint, 2 its port.
pub(super) fn server_row_rect(content: Rect, index: usize) -> Rect {
    let y = content.origin.y + GROUP_TITLE_BLOCK_H + index as f32 * line_h();
    line(content, y)
}

pub(super) fn server_switch_rect(content: Rect) -> Rect {
    switch_rect(server_row_rect(content, 0))
}

pub(super) fn port_field_rect(content: Rect) -> Rect {
    number_rect(server_row_rect(content, 2), 0, 1)
}

/// The endpoint's copy button, at the end of its row.
pub(super) fn endpoint_copy_rect(content: Rect) -> Rect {
    row_control_rect(server_row_rect(content, 1), COPY_BTN, COPY_BTN)
}

/// The well the endpoint stands in, as wide as its (monospace, so exactly
/// measurable) text while the row's label keeps its room.
pub(super) fn endpoint_field_rect(content: Rect, endpoint: &str) -> Rect {
    let copy = endpoint_copy_rect(content);
    let text_w = endpoint.chars().count() as f32 * ENDPOINT_FONT * 0.6;
    let room = copy.origin.x - COPY_GAP - content.origin.x - ENDPOINT_LABEL_ROOM;
    let w = (text_w + 2.0 * ENDPOINT_PAD).ceil().min(room.max(80.0));
    Rect::xywh(copy.origin.x - COPY_GAP - w, copy.origin.y, w, CONTROL_H)
}

/// The copy button on an open snippet, top right.
pub(super) fn snippet_copy_rect(snippet: Rect) -> Rect {
    Rect::xywh(
        snippet.origin.x + snippet.size.x - 4.0 - COPY_BTN,
        snippet.origin.y + 4.0,
        COPY_BTN,
        COPY_BTN,
    )
}

pub(super) fn agents_title_rect(content: Rect) -> Rect {
    group_title_rect(content, bottom(server_row_rect(content, 2)))
}

/// The agents the list shows, in Settings row order.
pub(super) fn visible_agents(settings: &AgentSettings) -> &'static [McpCli] {
    if settings.mcp_show_all_agents {
        &McpCli::DISPLAY
    } else {
        &McpCli::DISPLAY[..COLLAPSED_ROWS]
    }
}

pub(super) fn snippet_lines(content: Rect, settings: &AgentSettings, cli: McpCli) -> Vec<String> {
    let text_w = content.size.x - AGENT_TEXT_X - 2.0 * SNIPPET_PAD - COPY_BTN;
    let columns = (text_w / (SNIPPET_FONT * 0.6)).floor() as usize;
    wrap_snippet(
        &home_mcp_manual_snippet(cli, &settings.mcp_endpoint_url()),
        columns,
    )
}

/// One agent's block: its row and, when expanded, its path and snippet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct AgentRow {
    pub cli: McpCli,
    pub row: Rect,
    /// The snippet box (zero when collapsed).
    pub snippet: Rect,
}

impl AgentRow {
    pub(super) fn expanded(&self) -> bool {
        self.snippet.size.y > 0.0
    }

    /// The line over the snippet naming the file Set up writes.
    pub(super) fn path_rect(&self) -> Rect {
        Rect::xywh(
            self.snippet.origin.x,
            bottom(self.row),
            self.snippet.size.x,
            PATH_H,
        )
    }

    fn bottom(&self) -> f32 {
        if self.expanded() {
            bottom(self.snippet) + SNIPPET_GAP
        } else {
            bottom(self.row)
        }
    }
}

/// Set up / Remove at the end of an agent's row, as wide as its label.
pub(super) fn action_rect(
    row: Rect,
    widths: &mut LabelWidths<'_>,
    enabled: bool,
    locale: Locale,
) -> Rect {
    let key = if enabled {
        "home.mcp.remove"
    } else {
        "home.mcp.setUp"
    };
    let w = button_width(widths, de_i18n::translate(locale, key), false);
    row_control_rect(row, w, CONTROL_H)
}

pub(super) fn agent_rows(content: Rect, settings: &AgentSettings) -> Vec<AgentRow> {
    let mut y = bottom(agents_title_rect(content));
    visible_agents(settings)
        .iter()
        .map(|cli| {
            let row = line(content, y);
            let snippet = if settings.mcp_expanded_agent == Some(*cli) {
                let lines = snippet_lines(content, settings, *cli).len();
                Rect::xywh(
                    content.origin.x + AGENT_TEXT_X,
                    bottom(row) + PATH_H,
                    content.size.x - AGENT_TEXT_X,
                    (lines as f32 * SNIPPET_LINE + 16.0).max(COPY_BTN + 8.0),
                )
            } else {
                Rect::ZERO
            };
            let row = AgentRow {
                cli: *cli,
                row,
                snippet,
            };
            y = row.bottom();
            row
        })
        .collect()
}

/// The "Show N more agents" / "Show fewer" row.
pub(super) fn show_more_rect(content: Rect, settings: &AgentSettings) -> Rect {
    let y = agent_rows(content, settings)
        .last()
        .map_or(bottom(agents_title_rect(content)), AgentRow::bottom);
    line(content, y)
}

/// The last client that connected, under the list (or under the server on
/// hosts without the list).
pub(super) fn connected_rect(content: Rect, settings: &AgentSettings) -> Rect {
    let above = if cli_integrations_visible() {
        show_more_rect(content, settings)
    } else {
        server_row_rect(content, 2)
    };
    line(content, bottom(above))
}

/// Top of the built-in agent's servers.
pub(super) fn servers_top(content: Rect, settings: &AgentSettings) -> f32 {
    bottom(connected_rect(content, settings))
}

/// Row boxes for this tab, paired with their line count — walked by the
/// traversal layout test.
#[cfg(test)]
pub(super) fn row_boxes(content: Rect) -> Vec<(Rect, RowLines)> {
    let settings = AgentSettings::default();
    let mut boxes: Vec<_> = (0..3)
        .map(|index| (server_row_rect(content, index), RowLines::One))
        .collect();
    if cli_integrations_visible() {
        let rows = agent_rows(content, &settings);
        boxes.extend(rows.into_iter().map(|row| (row.row, RowLines::One)));
    }
    boxes
}

/// The tab's height when laid out `width` wide: an expanded snippet wraps
/// onto more lines in a narrow window.
pub(super) fn content_height_at(settings: &AgentSettings, width: f32) -> f32 {
    let origin = Rect::xywh(0.0, 0.0, width, 0.0);
    let end = if servers::visible(settings) {
        servers::bottom(origin, settings)
    } else {
        servers_top(origin, settings)
    };
    end + CONTENT_TAIL_PAD
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpHit {
    ToggleServer,
    /// Set up / Remove on an agent row (flips its config slot).
    ToggleCli(McpCli),
    /// The endpoint's copy button.
    CopyClientConfig,
    FocusPort,
    /// A press on an agent row outside its action: expand / collapse.
    ExpandCli(McpCli),
    CopySnippet(McpCli),
    ToggleShowAll,
    /// The built-in agent's servers.
    Agent(AgentMcpAction),
    None,
}

pub fn hit_test(
    content: Rect,
    settings: &AgentSettings,
    locale: Locale,
    scrolled: Point2D,
) -> McpHit {
    // Host-managed (embed): the extension owns the lifecycle — no
    // start/stop, no port editing; the endpoint still copies.
    let host_managed = settings.mcp_host_managed();
    if !host_managed && switch_target(server_switch_rect(content)).contains(scrolled) {
        return McpHit::ToggleServer;
    }
    if endpoint_copy_rect(content).contains(scrolled) {
        return McpHit::CopyClientConfig;
    }
    if !host_managed && !settings.mcp_server.running && port_field_rect(content).contains(scrolled)
    {
        return McpHit::FocusPort;
    }
    if cli_integrations_visible() {
        for row in agent_rows(content, settings) {
            let enabled = settings.mcp_cli_enabled[row.cli.index()];
            if action_rect(row.row, &mut LabelWidths::cached(), enabled, locale).contains(scrolled)
            {
                return McpHit::ToggleCli(row.cli);
            }
            if row.expanded() && snippet_copy_rect(row.snippet).contains(scrolled) {
                return McpHit::CopySnippet(row.cli);
            }
            if row.row.contains(scrolled) {
                return McpHit::ExpandCli(row.cli);
            }
        }
        if show_more_rect(content, settings).contains(scrolled) {
            return McpHit::ToggleShowAll;
        }
    }
    servers::hit_test(content, settings, locale, scrolled).map_or(McpHit::None, McpHit::Agent)
}

/// Whether a copy acknowledgement started at `copied_at` still shows.
pub(crate) fn copy_feedback_active(copied_at: Option<u64>, now_ms: u64) -> bool {
    copied_at.is_some_and(|at| now_ms.saturating_sub(at) < COPY_FEEDBACK_MS)
}

/// When the Settings copy acknowledgements (the MCP page's checks and
/// the Agents tab's install-command check) revert, so the frame loop
/// wakes for it instead of waiting on the next input event.
pub fn copy_feedback_deadline_ms(settings: &AgentSettings, now_ms: u64) -> Option<u64> {
    [
        settings.mcp_client_config_copied_at_ms,
        settings.mcp_snippet_copied_at_ms,
        settings.install_command_copied.as_ref().map(|(_, at)| *at),
    ]
    .into_iter()
    .flatten()
    .map(|at| at.saturating_add(COPY_FEEDBACK_MS))
    .filter(|deadline| *deadline > now_ms)
    .min()
}

#[cfg(test)]
#[path = "agent_settings_mcp_tests.rs"]
mod tests;
