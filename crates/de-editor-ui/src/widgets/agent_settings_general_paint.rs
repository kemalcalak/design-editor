//! Paint pass of the General page; the rows and their rects are in the
//! parent `agent_settings_general.rs`.

use super::*;
use crate::theme::Theme;
use crate::widgets::agent_settings_caret::paint_settings_input_view;
use crate::widgets::agent_settings_controls::{
    paint_field, paint_segments, paint_select, paint_settings_button, SettingsButton, CONTROL_FONT,
    CONTROL_WEIGHT, NUMBER_PAD_X,
};
use crate::widgets::agent_settings_rows::{
    paint_group_title, paint_row_hairline, paint_row_label, paint_row_status, paint_run,
};
use crate::widgets::agent_settings_switch::{paint_settings_switch, SETTINGS_SWITCH_W};
use crate::widgets::PaintCx;
use crate::Color;
use de_editor_core::agent_settings::{AgentSettings, SettingsFocus};
use de_editor_core::{AgentSettingsButton, ButtonPressTarget};
use jian_widgets::centered_text_baseline_y;

pub(in crate::widgets) fn paint_general_tab(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
    now_ms: u64,
) {
    for (item, rect) in items(content) {
        match item {
            GeneralItem::Title(key) => paint_group_title(cx, theme, rect, t_settings(ui, key), 0.0),
            GeneralItem::Row(row, last) => {
                paint_row(cx, theme, settings, ui, row, rect, now_ms);
                if !last {
                    paint_row_hairline(cx, theme, rect);
                }
            }
        }
    }
}

fn paint_row(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    row: GeneralRow,
    rect: Rect,
    now_ms: u64,
) {
    let mut reserved = 0.0;
    if let Some((_, on)) = row.switch(ui) {
        paint_settings_switch(cx, theme, switch_rect(rect), on);
        reserved = SETTINGS_SWITCH_W;
    }
    let segments = row.segments(ui);
    if !segments.labels.is_empty() {
        reserved = paint_segments(cx, theme, rect, &segments.labels, segments.active);
    }
    match row {
        GeneralRow::Language => {
            let select = language_select_rect(rect);
            paint_select(
                cx,
                theme,
                select,
                ui.effective_locale().display_name(),
                settings.language_menu.open
                    || settings.hover_button == Some(AgentSettingsButton::Language),
                ui.button_pressed(ButtonPressTarget::AgentSettings(
                    AgentSettingsButton::Language,
                )),
            );
            reserved = select.size.x;
        }
        GeneralRow::Nudge => {
            for large in [false, true] {
                paint_nudge(cx, theme, settings, ui, rect, large, now_ms);
            }
            reserved = rect.origin.x + rect.size.x - number_rect(rect, 0, 2).origin.x;
        }
        GeneralRow::AgentCursor => {
            paint_cursor_swatches(cx, theme, ui, rect);
            reserved = rect.origin.x + rect.size.x - cursor_swatch_rect(rect, 0).origin.x;
        }
        GeneralRow::AutoUpdate => return paint_auto_update(cx, theme, settings, ui, rect),
        GeneralRow::Memory => {
            return crate::widgets::agent_settings_general_memory::paint_memory_row(
                cx, theme, ui, rect,
            )
        }
        _ => {}
    }
    let desc = row.desc_key().map(|key| {
        let modifier = if cfg!(any(target_os = "windows", target_os = "linux")) {
            "Ctrl"
        } else {
            "⌘"
        };
        t_settings(ui, key).replace("{{key}}", modifier)
    });
    paint_row_label(
        cx,
        theme,
        rect,
        t_settings(ui, row.label_key()),
        desc.as_deref(),
        reserved,
    );
}

fn paint_nudge(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    row: Rect,
    large: bool,
    now_ms: u64,
) {
    let field = number_rect(row, usize::from(large), 2);
    let focused = settings.focus == Some(SettingsFocus::Nudge { large });
    paint_field(cx, theme, field, focused);
    let baseline = centered_text_baseline_y(field, CONTROL_FONT);
    let x = field.origin.x + NUMBER_PAD_X;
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
        let step = if large {
            ui.prefs.nudge_large_px
        } else {
            ui.prefs.nudge_px
        };
        paint_run(
            cx,
            &step.to_string(),
            CONTROL_FONT,
            CONTROL_WEIGHT,
            theme.foreground,
            Point2D::new(x, baseline),
        );
    }
    paint_run(
        cx,
        "px",
        11.0,
        500,
        theme.muted_subtle,
        Point2D::new(field.origin.x + field.size.x - 22.0, baseline),
    );
}

/// One swatch per style, drawing its silhouette; the one in use has a ring.
fn paint_cursor_swatches(cx: &mut PaintCx<'_>, theme: &Theme, ui: &EditorUiState, row: Rect) {
    for (index, style) in PencilCursorStyle::ALL.iter().enumerate() {
        let swatch = cursor_swatch_rect(row, index);
        let active = ui.pencil_cursor_style == *style;
        cx.backend.fill_round_rect(swatch, 7.0, theme.muted);
        if active {
            cx.backend
                .stroke_round_rect(swatch, 7.0, theme.primary, 1.5);
        }
        crate::widgets::canvas_agent_cursor::paint_cursor_swatch(
            cx,
            *style,
            Point2D::new(swatch.origin.x + 5.0, swatch.origin.y + 3.0),
            theme.primary,
        );
    }
}

/// The release check's state rides the row's own second line.
fn paint_auto_update(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    row: Rect,
) {
    let mut left = switch_rect(row).origin.x;
    if let Some((label, hit)) = update_button(ui) {
        let rect = update_button_rect(row, &mut LabelWidths::measuring(&mut *cx.backend), label);
        left = rect.origin.x;
        let kind = if hit == GeneralHit::UpdateButton {
            SettingsButton::Primary
        } else {
            SettingsButton::Secondary
        };
        let button = AgentSettingsButton::Update;
        paint_settings_button(
            cx,
            theme,
            rect,
            label,
            None,
            kind,
            settings.hover_button == Some(button),
            ui.button_pressed(ButtonPressTarget::AgentSettings(button)),
        );
    }
    paint_row_status(
        cx,
        theme,
        row,
        row.origin.x,
        t_settings(ui, GeneralRow::AutoUpdate.label_key()),
        &update_status_line(ui),
        status_color(theme, &ui.update_status),
        row.origin.x + row.size.x - left,
    );
}

/// The state, and what it means where that is not plain from the name.
fn update_status_line(ui: &EditorUiState) -> String {
    let status = update_status_text(ui);
    match ui.update_status {
        UpdateStatus::Error => {
            format!(
                "{status} · {}",
                t_settings(ui, "settings.system.errorDescription")
            )
        }
        _ => status,
    }
}

fn status_color(theme: &Theme, status: &UpdateStatus) -> Color {
    match status {
        UpdateStatus::Idle => theme.muted_subtle,
        UpdateStatus::Checking => theme.primary,
        UpdateStatus::UpToDate => theme.status_success,
        UpdateStatus::Available { .. } => theme.status_warning,
        UpdateStatus::Error => theme.destructive,
    }
}

/// The open Language list, over the page and inside the window.
pub(in crate::widgets) fn paint_language_menu(
    cx: &mut PaintCx<'_>,
    ui: &EditorUiState,
    panel: Rect,
    content: Rect,
    scroll: f32,
) {
    let picker = language_picker(ui);
    if picker.state.open {
        picker.paint_select(cx, language_anchor(content, scroll), panel);
    }
}
