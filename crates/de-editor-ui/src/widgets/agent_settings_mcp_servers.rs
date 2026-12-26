//! "Servers the built-in agent can use" on the MCP page (#402): one row per
//! configured server with its state, a switch and a bin, and the title's
//! two actions: the list as JSON, and a menu of servers to add. The list
//! itself is `de_editor_core::agent_mcp_servers`.

use crate::theme::Theme;
use crate::widgets::agent_settings_controls::{
    button_width, paint_icon_button, paint_settings_button, switch_rect, switch_target,
    SettingsButton, CONTROL_FONT, CONTROL_H,
};
use crate::widgets::agent_settings_i18n::t as t_settings;
use crate::widgets::agent_settings_mcp::servers_top;
use crate::widgets::agent_settings_metrics::ROW_TEXT_GAP;
use crate::widgets::agent_settings_rows::{
    fit_text_weighted, group_title_rect, paint_group_title, paint_row_hairline, paint_row_label,
    paint_row_status, paint_run, row_control_rect, row_height, RowLines, ROW_DESC_FONT,
    ROW_DESC_WEIGHT,
};
use crate::widgets::agent_settings_switch::paint_settings_switch;
use crate::widgets::button::paint_button_feedback_wash;
use crate::widgets::icons::Icon;
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};
use de_editor_core::agent_mcp_servers::{
    AgentMcpAction, AgentMcpPreset, AgentMcpServer, AgentMcpStatus,
};
use de_editor_core::agent_settings::AgentSettings;
use de_editor_core::editor_ui_state::EditorUiState;
use de_editor_core::{AgentSettingsButton, ButtonPressTarget};
use de_i18n::Locale;
use jian_widgets::centered_text_baseline_y;

const TITLE_BUTTON_H: f32 = 24.0;
/// What the title needs beside its buttons.
const TITLE_ROOM: f32 = 220.0;
const ICON_BUTTON_W: f32 = 28.0;
const MENU_W: f32 = 200.0;
const MENU_ROW_H: f32 = 30.0;
const MENU_PAD: f32 = 4.0;
const MENU_GAP: f32 = 4.0;

/// The desktop runs these servers. An embedded editor's agent is its
/// host's, and a wasm build cannot start one.
pub(super) fn visible(settings: &AgentSettings) -> bool {
    !cfg!(target_arch = "wasm32") && !settings.mcp_host_managed()
}

fn status<'a>(settings: &'a AgentSettings, server: &AgentMcpServer) -> Option<&'a AgentMcpStatus> {
    server
        .enabled
        .then(|| settings.agent_mcp_ui.status.get(&server.name))?
}

/// A failure takes a second line, for what went wrong.
fn lines(settings: &AgentSettings, server: &AgentMcpServer) -> RowLines {
    match status(settings, server) {
        Some(AgentMcpStatus::Failed(_)) => RowLines::Two,
        _ => RowLines::One,
    }
}

fn title_rect(content: Rect, settings: &AgentSettings) -> Rect {
    group_title_rect(content, servers_top(content, settings))
}

/// "Edit JSON", then "Add server", at the right of the title.
fn title_buttons(title: Rect, widths: &mut LabelWidths<'_>, locale: Locale) -> [Rect; 2] {
    let mut width = |key| button_width(widths, de_i18n::translate(locale, key), true);
    let (mut edit, mut add) = (
        width("settings.mcp.editJson"),
        width("settings.mcp.addServer"),
    );
    // In a narrow window the title keeps its words and the buttons lose
    // theirs, the plainer one first.
    if edit + add > title.size.x - TITLE_ROOM {
        edit = ICON_BUTTON_W;
    }
    if edit + add > title.size.x - TITLE_ROOM {
        add = ICON_BUTTON_W;
    }
    let mut add = row_control_rect(title, add, TITLE_BUTTON_H);
    // The label, not the box around it, lines up with the rows' controls.
    add.origin.x += 8.0;
    let mut edit = row_control_rect(title, edit, TITLE_BUTTON_H);
    edit.origin.x = add.origin.x - edit.size.x;
    [edit, add]
}

fn rows(content: Rect, settings: &AgentSettings) -> Vec<Rect> {
    let title = title_rect(content, settings);
    let mut y = title.origin.y + title.size.y;
    settings
        .agent_mcp_servers
        .iter()
        .map(|server| {
            let h = row_height(lines(settings, server));
            let row = Rect::xywh(content.origin.x, y, content.size.x, h);
            y += h;
            row
        })
        .collect()
}

fn empty_rect(content: Rect, settings: &AgentSettings) -> Rect {
    let title = title_rect(content, settings);
    Rect::xywh(
        content.origin.x,
        title.origin.y + title.size.y,
        content.size.x,
        row_height(RowLines::One),
    )
}

pub(super) fn bottom(content: Rect, settings: &AgentSettings) -> f32 {
    let last = rows(content, settings)
        .last()
        .copied()
        .unwrap_or_else(|| empty_rect(content, settings));
    last.origin.y + last.size.y
}

fn remove_rect(row: Rect) -> Rect {
    let switch = switch_rect(row);
    Rect::xywh(
        switch.origin.x - 10.0 - CONTROL_H,
        row.origin.y + (row.size.y - CONTROL_H) / 2.0,
        CONTROL_H,
        CONTROL_H,
    )
}

pub(super) fn hit_test(
    content: Rect,
    settings: &AgentSettings,
    locale: Locale,
    scrolled: Point2D,
) -> Option<AgentMcpAction> {
    if !visible(settings) {
        return None;
    }
    let title = title_rect(content, settings);
    let [edit, add] = title_buttons(title, &mut LabelWidths::cached(), locale);
    if edit.contains(scrolled) {
        return Some(AgentMcpAction::EditJson);
    }
    if add.contains(scrolled) {
        return Some(AgentMcpAction::ToggleAddMenu);
    }
    let rows = rows(content, settings);
    let index = rows.iter().position(|row| row.contains(scrolled))?;
    if switch_target(switch_rect(rows[index])).contains(scrolled) {
        Some(AgentMcpAction::Toggle(index))
    } else if remove_rect(rows[index]).contains(scrolled) {
        Some(AgentMcpAction::Remove(index))
    } else {
        None
    }
}

pub(super) fn paint_servers(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
) {
    let t = |key| t_settings(ui, key);
    let title = title_rect(content, settings);
    let buttons = title_buttons(
        title,
        &mut LabelWidths::measuring(&mut *cx.backend),
        ui.effective_locale(),
    );
    let reserved = title.origin.x + title.size.x - buttons[0].origin.x + 8.0;
    let heading = t("settings.mcp.sectionServers");
    paint_group_title(cx, theme, title, heading, reserved);
    let actions = [
        (
            "settings.mcp.editJson",
            Icon::Braces,
            AgentMcpAction::EditJson,
        ),
        (
            "settings.mcp.addServer",
            Icon::Plus,
            AgentMcpAction::ToggleAddMenu,
        ),
    ];
    for (rect, (label, icon, action)) in buttons.into_iter().zip(actions) {
        let (hovered, pressed) = feedback(settings, ui, action);
        let ghost = SettingsButton::Ghost;
        if rect.size.x <= ICON_BUTTON_W {
            let ink = theme.muted_foreground;
            paint_icon_button(cx, theme, rect, icon, ink, hovered, pressed);
        } else {
            let icon = Some(icon);
            paint_settings_button(cx, theme, rect, t(label), icon, ghost, hovered, pressed);
        }
    }

    if settings.agent_mcp_servers.is_empty() {
        let row = empty_rect(content, settings);
        let text = t("settings.mcp.noServers");
        let text = fit_text_weighted(cx, text, row.size.x, ROW_DESC_FONT, ROW_DESC_WEIGHT);
        let origin = Point2D::new(row.origin.x, centered_text_baseline_y(row, ROW_DESC_FONT));
        let ink = theme.muted_foreground;
        paint_run(cx, &text, ROW_DESC_FONT, ROW_DESC_WEIGHT, ink, origin);
        return;
    }
    let rows = rows(content, settings);
    let last = rows.len() - 1;
    for (index, (server, row)) in settings.agent_mcp_servers.iter().zip(rows).enumerate() {
        paint_server_row(cx, theme, settings, ui, server, index, row);
        if index != last {
            paint_row_hairline(cx, theme, row);
        }
    }
}

/// `text` with its `{{name}}` places filled in.
pub(super) fn fill(text: &str, values: Vec<(&'static str, String)>) -> String {
    values
        .into_iter()
        .fold(text.to_owned(), |text, (name, value)| {
            text.replace(&format!("{{{{{name}}}}}"), &value)
        })
}

fn feedback(settings: &AgentSettings, ui: &EditorUiState, action: AgentMcpAction) -> (bool, bool) {
    let button = AgentSettingsButton::AgentMcp(action);
    (
        settings.hover_button == Some(button),
        ui.button_pressed(ButtonPressTarget::AgentSettings(button)),
    )
}

fn paint_server_row(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    server: &AgentMcpServer,
    index: usize,
    row: Rect,
) {
    let t = |key| t_settings(ui, key);
    paint_settings_switch(cx, theme, switch_rect(row), server.enabled);
    let remove = remove_rect(row);
    let (hovered, pressed) = feedback(settings, ui, AgentMcpAction::Remove(index));
    let ink = theme.muted_foreground;
    paint_icon_button(cx, theme, remove, Icon::Trash, ink, hovered, pressed);

    let edge = row.origin.x + row.size.x;
    let state = match status(settings, server) {
        Some(AgentMcpStatus::Failed(failure)) => {
            let (key, values) = failure.message();
            let message = &fill(t(key), values);
            let reserved = edge - remove.origin.x;
            let (name, red) = (&server.name, theme.destructive);
            paint_row_status(cx, theme, row, row.origin.x, name, message, red, reserved);
            return;
        }
        Some(AgentMcpStatus::Ready { tools, left_out }) => {
            let key = if *left_out == 0 {
                "settings.mcp.toolCount"
            } else {
                "settings.mcp.toolCountSome"
            };
            t(key)
                .replace("{{count}}", &tools.to_string())
                .replace("{{total}}", &(tools + left_out).to_string())
        }
        Some(AgentMcpStatus::Connecting) => t("settings.mcp.connecting").to_string(),
        None if server.needs_setup() => t("settings.mcp.notSetUp").to_string(),
        None => String::new(),
    };
    let right = remove.origin.x - 6.0;
    let left = super::agent_settings_mcp::paint_state(cx, row, right, &state, ink, None);
    paint_row_label(cx, theme, row, &server.name, None, edge - left);
}

/// The menu's entries: what is not in the list yet, then any other server.
fn menu_actions(settings: &AgentSettings) -> Vec<AgentMcpAction> {
    let listed = |preset: &AgentMcpPreset| {
        let mut servers = settings.agent_mcp_servers.iter();
        servers.any(|server| server.name == preset.name())
    };
    AgentMcpPreset::ALL
        .into_iter()
        .filter(|preset| !listed(preset))
        .map(AgentMcpAction::AddPreset)
        .chain([AgentMcpAction::AddCustom])
        .collect()
}

/// The open "Add server" menu on screen: under its button, or over it when
/// the window ends first.
fn menu_rect(
    ui: &EditorUiState,
    panel: Rect,
    content: Rect,
    scroll: f32,
    widths: &mut LabelWidths<'_>,
) -> Rect {
    let settings = &ui.agent_settings;
    let title = title_rect(content, settings);
    let [_, add] = title_buttons(title, widths, ui.effective_locale());
    let h = menu_actions(settings).len() as f32 * MENU_ROW_H + 2.0 * MENU_PAD;
    let top = add.origin.y - scroll;
    let below = top + add.size.y + MENU_GAP;
    let y = if below + h > panel.origin.y + panel.size.y - MENU_GAP {
        (top - MENU_GAP - h).max(panel.origin.y + MENU_GAP)
    } else {
        below
    };
    Rect::xywh(content.origin.x + content.size.x - MENU_W, y, MENU_W, h)
}

fn menu_row(menu: Rect, index: usize) -> Rect {
    Rect::xywh(
        menu.origin.x + MENU_PAD,
        menu.origin.y + MENU_PAD + index as f32 * MENU_ROW_H,
        menu.size.x - 2.0 * MENU_PAD,
        MENU_ROW_H,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AddMenuHit {
    Action(AgentMcpAction),
    Inside,
    Outside,
}

/// What `point` (on screen) meets of the open menu.
pub(super) fn add_menu_hit(
    ui: &EditorUiState,
    panel: Rect,
    content: Rect,
    scroll: f32,
    point: Point2D,
) -> AddMenuHit {
    let menu = menu_rect(ui, panel, content, scroll, &mut LabelWidths::cached());
    if !menu.contains(point) {
        return AddMenuHit::Outside;
    }
    menu_actions(&ui.agent_settings)
        .into_iter()
        .enumerate()
        .find(|(index, _)| menu_row(menu, *index).contains(point))
        .map_or(AddMenuHit::Inside, |(_, action)| AddMenuHit::Action(action))
}

pub(super) fn paint_add_menu(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    ui: &EditorUiState,
    panel: Rect,
    content: Rect,
    scroll: f32,
) {
    let settings = &ui.agent_settings;
    if !settings.agent_mcp_ui.add_menu_open {
        return;
    }
    let mut widths = LabelWidths::measuring(&mut *cx.backend);
    let menu = menu_rect(ui, panel, content, scroll, &mut widths);
    cx.backend.fill_round_rect(menu, 8.0, theme.popover);
    cx.backend.stroke_round_rect(menu, 8.0, theme.border, 1.0);
    for (index, action) in menu_actions(settings).into_iter().enumerate() {
        let row = menu_row(menu, index);
        let (hovered, pressed) = feedback(settings, ui, action);
        if hovered || pressed {
            paint_button_feedback_wash(cx.backend, theme, row, 6.0, hovered, pressed);
        }
        let label = match action {
            AgentMcpAction::AddPreset(preset) => preset.name(),
            _ => t_settings(ui, "settings.mcp.customServer"),
        };
        let budget = row.size.x - ROW_TEXT_GAP;
        let label = fit_text_weighted(cx, label, budget, CONTROL_FONT, 600);
        let origin = Point2D::new(
            row.origin.x + ROW_TEXT_GAP / 2.0,
            centered_text_baseline_y(row, CONTROL_FONT),
        );
        paint_run(cx, &label, CONTROL_FONT, 600, theme.foreground, origin);
    }
}

#[cfg(test)]
#[path = "agent_settings_mcp_servers_tests.rs"]
mod tests;
