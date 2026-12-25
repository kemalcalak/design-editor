//! Paint pass for the MCP page; geometry lives in the parent
//! `agent_settings_mcp.rs`.

use super::*;
use crate::theme::Theme;
use crate::widgets::agent_settings_caret::paint_settings_input_view;
use crate::widgets::agent_settings_controls::{
    paint_field, paint_icon_button, paint_settings_button, SettingsButton, CONTROL_FONT, CONTROL_R,
    NUMBER_PAD_X, SELECT_CHEVRON,
};
use crate::widgets::agent_settings_i18n::t as t_settings;
use crate::widgets::agent_settings_rows::{
    fit_text_weighted, measure_settings_text, paint_group_title, paint_row_hairline,
    paint_row_label, paint_row_label_at, paint_run, ROW_DESC_FONT, ROW_DESC_WEIGHT, STATUS_DOT,
    STATUS_DOT_GAP,
};
use crate::widgets::agent_settings_switch::paint_settings_switch;
use crate::widgets::home_surface::MONO;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::text_metrics;
use crate::widgets::PaintCx;
use crate::{Color, TextLayout};
use de_editor_core::agent_settings::SettingsFocus;
use de_editor_core::editor_ui_state::EditorUiState;
use de_editor_core::home_mcp_setup::{home_mcp_agent_name, home_mcp_config_path};
use de_editor_core::{AgentSettingsButton, ButtonPressTarget};
use jian_widgets::centered_text_baseline_y;

fn mono(cx: &mut PaintCx<'_>, content: &str, size: f32, color: Color, origin: Point2D) {
    let layout = TextLayout::single_run(content, MONO, size, color.to_jian(), Point2D::ZERO);
    cx.backend.draw_text(&layout, origin);
}

/// A state left of a row's control: `text` ending at `right`, behind a dot
/// when it has one. Returns its left edge.
pub(in crate::widgets) fn paint_state(
    cx: &mut PaintCx<'_>,
    row: Rect,
    right: f32,
    text: &str,
    ink: Color,
    dot: Option<Color>,
) -> f32 {
    let x = right - measure_settings_text(cx, text, ROW_DESC_FONT, ROW_DESC_WEIGHT);
    let origin = Point2D::new(x, centered_text_baseline_y(row, ROW_DESC_FONT));
    paint_run(cx, text, ROW_DESC_FONT, ROW_DESC_WEIGHT, ink, origin);
    let Some(dot) = dot else {
        return x;
    };
    let left = x - STATUS_DOT_GAP - STATUS_DOT;
    let y = row.origin.y + (row.size.y - STATUS_DOT) / 2.0;
    cx.backend
        .fill_oval(Rect::xywh(left, y, STATUS_DOT, STATUS_DOT), dot);
    left
}

fn copy_button(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    rect: Rect,
    copied: bool,
    hovered: bool,
    pressed: bool,
) {
    let (icon, ink) = if copied {
        (Icon::Check, theme.status_success)
    } else {
        (Icon::Copy, theme.muted_foreground)
    };
    paint_icon_button(cx, theme, rect, icon, ink, hovered, pressed);
}

pub(in crate::widgets) fn paint_mcp_tab(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
    now_ms: u64,
) {
    paint_server(cx, theme, settings, ui, content, now_ms);
    if cli_integrations_visible() {
        paint_agents(cx, theme, settings, ui, content, now_ms);
    }
    paint_connected(cx, theme, settings, ui, content);
    if servers::visible(settings) {
        servers::paint_servers(cx, theme, settings, ui, content);
    }
}

fn paint_server(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
    now_ms: u64,
) {
    let t = |key| t_settings(ui, key);
    let title = t("settings.mcp.sectionServer");
    paint_group_title(cx, theme, server_title_rect(content), title, 0.0);

    // Host-managed (embed): the extension's proxy is alive by the time any
    // editor mounts, so the server reads as running at the host's port, and
    // has no switch: the extension owns its lifecycle.
    let host_managed = settings.mcp_host_managed();
    let running = host_managed || settings.mcp_server.running;
    let row = server_row_rect(content, 0);
    let mut right = row.origin.x + row.size.x;
    if !host_managed {
        let switch = server_switch_rect(content);
        paint_settings_switch(cx, theme, switch, running);
        right = switch.origin.x - 12.0;
    }
    let (state, dot) = if running {
        ("settings.mcp.running", theme.status_success)
    } else {
        ("settings.mcp.stopped", theme.muted_subtle)
    };
    let left = paint_state(cx, row, right, t(state), theme.muted_foreground, Some(dot));
    let name = t("settings.mcp.editorServer");
    paint_row_label(cx, theme, row, name, None, row.origin.x + row.size.x - left);
    paint_row_hairline(cx, theme, row);

    let row = server_row_rect(content, 1);
    let url = settings.mcp_endpoint_url();
    let well = endpoint_field_rect(content, &url);
    cx.backend.fill_round_rect(well, CONTROL_R, theme.muted);
    let budget = well.size.x - 2.0 * ENDPOINT_PAD;
    let shown = text_metrics::fit_in_family(cx.backend, &url, budget, ENDPOINT_FONT, MONO);
    mono(
        cx,
        &shown,
        ENDPOINT_FONT,
        theme.foreground,
        Point2D::new(
            well.origin.x + ENDPOINT_PAD,
            centered_text_baseline_y(well, ENDPOINT_FONT),
        ),
    );
    copy_button(
        cx,
        theme,
        endpoint_copy_rect(content),
        copy_feedback_active(settings.mcp_client_config_copied_at_ms, now_ms),
        settings.hover_mcp_client_config_copy,
        ui.button_pressed(ButtonPressTarget::AgentSettings(
            AgentSettingsButton::McpClientConfigCopy,
        )),
    );
    let reserved = row.origin.x + row.size.x - well.origin.x;
    paint_row_label(cx, theme, row, t("home.mcp.endpoint"), None, reserved);
    paint_row_hairline(cx, theme, row);

    paint_port(cx, theme, settings, ui, content, now_ms);
}

/// The port: a field while the server is stopped, plain text while it runs.
fn paint_port(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
    now_ms: u64,
) {
    let row = server_row_rect(content, 2);
    let field = port_field_rect(content);
    let label = t_settings(ui, "settings.mcp.port");
    paint_row_label(cx, theme, row, label, None, field.size.x);
    let baseline = centered_text_baseline_y(field, CONTROL_FONT);
    if settings.mcp_host_managed() || settings.mcp_server.running {
        let port = match settings.embed_mcp_port_text() {
            Some(port) if settings.mcp_host_managed() => port.to_string(),
            _ => settings.mcp_server.port.to_string(),
        };
        let right = row.origin.x + row.size.x;
        paint_state(cx, row, right, &port, theme.muted_foreground, None);
        return;
    }
    let focused = settings.focus == Some(SettingsFocus::McpPort);
    paint_field(cx, theme, field, focused);
    if focused {
        paint_settings_input_view(
            cx,
            theme,
            ui,
            field,
            CONTROL_FONT,
            NUMBER_PAD_X,
            baseline,
            now_ms,
            "",
        );
    } else {
        paint_run(
            cx,
            &settings.mcp_server.port.to_string(),
            CONTROL_FONT,
            500,
            theme.foreground,
            Point2D::new(field.origin.x + NUMBER_PAD_X, baseline),
        );
    }
}

fn paint_agents(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
    now_ms: u64,
) {
    let title = t_settings(ui, "settings.mcp.sectionAgents");
    paint_group_title(cx, theme, agents_title_rect(content), title, 0.0);
    for row in agent_rows(content, settings) {
        paint_agent_row(cx, theme, settings, ui, content, &row, now_ms);
    }

    let more = show_more_rect(content, settings);
    let hidden = McpCli::DISPLAY.len() - COLLAPSED_ROWS;
    let label = if settings.mcp_show_all_agents {
        t_settings(ui, "settings.mcp.showFewer").to_string()
    } else {
        t_settings(ui, "settings.mcp.showMore").replace("{{count}}", &hidden.to_string())
    };
    paint_run(
        cx,
        &label,
        ROW_DESC_FONT,
        600,
        theme.muted_foreground,
        Point2D::new(
            more.origin.x + AGENT_TEXT_X,
            centered_text_baseline_y(more, ROW_DESC_FONT),
        ),
    );
    paint_row_hairline(cx, theme, more);
}

fn paint_agent_row(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
    row: &AgentRow,
    now_ms: u64,
) {
    let r = row.row;
    let icon = if row.expanded() {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    draw_icon(
        cx.backend,
        icon,
        Point2D::new(r.origin.x, r.origin.y + (r.size.y - SELECT_CHEVRON) / 2.0),
        SELECT_CHEVRON,
        theme.muted_foreground,
        1.7,
    );

    let enabled = settings.mcp_cli_enabled[row.cli.index()];
    let action = action_rect(
        r,
        &mut LabelWidths::measuring(&mut *cx.backend),
        enabled,
        ui.effective_locale(),
    );
    let (label, kind) = if enabled {
        ("home.mcp.remove", SettingsButton::Ghost)
    } else {
        ("home.mcp.setUp", SettingsButton::Secondary)
    };
    let label = t_settings(ui, label);
    paint_settings_button(cx, theme, action, label, None, kind, false, false);
    let mut left = action.origin.x;
    if enabled {
        let added = t_settings(ui, "home.mcp.added");
        let dot = Some(theme.status_success);
        left = paint_state(cx, r, left - 4.0, added, theme.muted_foreground, dot);
    }
    paint_row_label_at(
        cx,
        theme,
        r,
        r.origin.x + AGENT_TEXT_X,
        home_mcp_agent_name(row.cli),
        None,
        r.origin.x + r.size.x - left,
    );
    if !row.expanded() {
        paint_row_hairline(cx, theme, r);
        return;
    }

    let path = row.path_rect();
    mono(
        cx,
        home_mcp_config_path(row.cli),
        SNIPPET_FONT,
        theme.muted_foreground,
        Point2D::new(path.origin.x, path.origin.y + 12.0),
    );
    let snippet = row.snippet;
    cx.backend.fill_round_rect(snippet, CONTROL_R, theme.muted);
    for (i, line) in snippet_lines(content, settings, row.cli).iter().enumerate() {
        mono(
            cx,
            line,
            SNIPPET_FONT,
            theme.foreground,
            Point2D::new(
                snippet.origin.x + SNIPPET_PAD,
                snippet.origin.y + 8.0 + i as f32 * SNIPPET_LINE + 12.5,
            ),
        );
    }
    let copied = copy_feedback_active(settings.mcp_snippet_copied_at_ms, now_ms);
    copy_button(cx, theme, snippet_copy_rect(snippet), copied, false, false);
}

fn paint_connected(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
) {
    let row = connected_rect(content, settings);
    let right = row.origin.x + row.size.x;
    let label = t_settings(ui, "settings.mcp.lastConnected");
    let label_w = measure_settings_text(cx, label, ROW_DESC_FONT, 600);
    let budget = (row.size.x - label_w - 40.0).max(0.0);
    let (name, dot) = match &ui.home.mcp_client {
        Some(name) => (name.as_str(), Some(theme.status_success)),
        None => (t_settings(ui, "home.mcp.noAgent"), None),
    };
    let name = fit_text_weighted(cx, name, budget, ROW_DESC_FONT, ROW_DESC_WEIGHT);
    let left = paint_state(cx, row, right, &name, theme.muted_foreground, dot);
    paint_row_label(cx, theme, row, label, None, right - left);
}
