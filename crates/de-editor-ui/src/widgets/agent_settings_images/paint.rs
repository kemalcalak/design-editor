//! Paint pass of the Images page. Geometry comes from `layout` alone, so
//! what is painted is what is pressed.

use super::*;
use crate::widgets::agent_settings_controls::{
    paint_icon_button, paint_select, paint_settings_button, SettingsButton, SELECT_CHEVRON,
};
use crate::widgets::agent_settings_images_parts::{
    paint_profile_field, paint_provider_menu, paint_search_field, paint_test_status,
};
use crate::widgets::agent_settings_rows::{
    fit_text_weighted, measure_settings_text, paint_group_title, paint_row_hairline,
    paint_row_label, paint_row_label_at, paint_row_status, paint_run, ROW_DESC_FONT,
    ROW_DESC_WEIGHT,
};
use crate::widgets::button::paint_button_feedback_wash;
use crate::widgets::label_widths::LabelWidths;
use jian_widgets::centered_text_baseline_y;

pub(in crate::widgets) fn paint_images_tab(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
    now_ms: u64,
) {
    paint_search(cx, theme, settings, ui, content, now_ms);
    paint_generation(cx, theme, settings, ui, content, now_ms);
}

fn pressed(ui: &EditorUiState, button: AgentSettingsButton) -> bool {
    ui.button_pressed(ButtonPressTarget::AgentSettings(button))
}

/// A chevron at `rect`: down while what it opens is open.
fn chevron(cx: &mut PaintCx<'_>, theme: &Theme, origin: Point2D, open: bool) {
    let icon = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    draw_icon(
        cx.backend,
        icon,
        origin,
        SELECT_CHEVRON,
        theme.muted_foreground,
        1.7,
    );
}

fn paint_search(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
    now_ms: u64,
) {
    let title = t_settings(ui, "settings.images.search");
    paint_group_title(cx, theme, search_title_rect(content), title, 0.0);

    let row = advanced_toggle_rect_for_ui(content);
    let advanced = t_settings(ui, "settings.images.advanced");
    let advanced_w = measure_settings_text(cx, advanced, ROW_DESC_FONT, 600);
    let right = row.origin.x + row.size.x;
    chevron(
        cx,
        theme,
        Point2D::new(
            right - SELECT_CHEVRON,
            row.origin.y + (row.size.y - SELECT_CHEVRON) / 2.0,
        ),
        settings.images_advanced_open,
    );
    let reserved = SELECT_CHEVRON + 6.0 + advanced_w;
    paint_run(
        cx,
        advanced,
        ROW_DESC_FONT,
        600,
        theme.muted_foreground,
        Point2D::new(
            right - reserved,
            centered_text_baseline_y(row, ROW_DESC_FONT),
        ),
    );
    let (status, color) = if settings.images_search_ready {
        ("settings.images.ready", theme.status_success)
    } else {
        ("settings.images.notConfigured", theme.muted_subtle)
    };
    let status = t_settings(ui, status);
    paint_row_status(
        cx,
        theme,
        row,
        row.origin.x,
        "Openverse",
        status,
        color,
        reserved,
    );
    if settings.images_advanced_open {
        paint_credentials(cx, theme, settings, ui, content, now_ms);
    }
}

fn paint_credentials(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
    now_ms: u64,
) {
    let note = search_note_rect(content);
    let text = t_settings(ui, "settings.images.oauthLabel");
    let text = fit_text_weighted(cx, text, note.size.x, ROW_DESC_FONT, ROW_DESC_WEIGHT);
    paint_run(
        cx,
        &text,
        ROW_DESC_FONT,
        ROW_DESC_WEIGHT,
        theme.muted_foreground,
        Point2D::new(note.origin.x, centered_text_baseline_y(note, ROW_DESC_FONT)),
    );
    for (index, field) in [ImageSearchField::ClientId, ImageSearchField::ClientSecret]
        .into_iter()
        .enumerate()
    {
        let row = search_row_rect(content, index);
        let input = search_field_rect_for_ui(content, index);
        paint_search_field(cx, theme, settings, ui, field, row, input, now_ms);
    }
    paint_register_link(cx, settings, ui, content);
    let btn = test_btn_rect_for_ui(content, settings);
    paint_test_status(cx, theme, ui, settings.images_search_test_status, btn);
    paint_settings_button(
        cx,
        theme,
        btn,
        t_settings(ui, "settings.images.test"),
        None,
        SettingsButton::Secondary,
        settings.hover_image_search_test_button,
        pressed(ui, AgentSettingsButton::ImageSearchTest),
    );
}

fn paint_register_link(
    cx: &mut PaintCx<'_>,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
) {
    let ink =
        crate::widgets::home_surface::HomePalette::for_mode(ui.effective_theme_mode()).accent_ink();
    let rect = register_link_rect_for_ui(content);
    let text = t_settings(ui, "settings.images.registerLink");
    let text = fit_text_weighted(cx, text, rect.size.x - 20.0, ROW_DESC_FONT, 600);
    let w = measure_settings_text(cx, &text, ROW_DESC_FONT, 600);
    let baseline = centered_text_baseline_y(rect, ROW_DESC_FONT);
    paint_run(
        cx,
        &text,
        ROW_DESC_FONT,
        600,
        ink,
        Point2D::new(rect.origin.x, baseline),
    );
    if settings.hover_image_search_register_link {
        cx.backend
            .fill_rect(Rect::xywh(rect.origin.x, baseline + 3.0, w, 1.0), ink);
    }
    draw_icon(
        cx.backend,
        Icon::ArrowUpRight,
        Point2D::new(
            rect.origin.x + w + 5.0,
            rect.origin.y + (rect.size.y - 13.0) / 2.0,
        ),
        13.0,
        ink,
        1.7,
    );
}

fn paint_generation(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    content: Rect,
    now_ms: u64,
) {
    let label = t_settings(ui, "settings.images.add");
    let widths = &mut LabelWidths::measuring(&mut *cx.backend);
    let add = add_btn_rect(content, settings, label, widths);
    paint_group_title(
        cx,
        theme,
        generation_title_rect(content, settings),
        t_settings(ui, "settings.images.generation"),
        add.size.x + 12.0,
    );
    paint_settings_button(
        cx,
        theme,
        add,
        label,
        None,
        SettingsButton::Ghost,
        settings.hover_image_gen_add_button,
        pressed(ui, AgentSettingsButton::ImageGenAdd),
    );
    if settings.image_gen_profiles.is_empty() {
        let row = empty_rect(content, settings);
        let hint = t_settings(ui, "settings.images.empty");
        let hint = fit_text_weighted(cx, hint, row.size.x, ROW_DESC_FONT, ROW_DESC_WEIGHT);
        paint_run(
            cx,
            &hint,
            ROW_DESC_FONT,
            ROW_DESC_WEIGHT,
            theme.muted_foreground,
            Point2D::new(row.origin.x, centered_text_baseline_y(row, ROW_DESC_FONT)),
        );
        return;
    }
    let last = settings.image_gen_profiles.len() - 1;
    for index in 0..settings.image_gen_profiles.len() {
        let row = profile_row_rect_for_ui(content, settings, index);
        paint_profile(cx, theme, settings, ui, index, row, now_ms);
        if index != last {
            paint_row_hairline(cx, theme, row);
        }
    }
    // Over the rows below it.
    if let Some(index) = settings.image_gen_provider_menu_open {
        if let Some(profile) = settings.image_gen_profiles.get(index) {
            let row = profile_row_rect_for_ui(content, settings, index);
            paint_open_menu(cx, theme, settings, ui, index, profile.provider, row);
        }
    }
}

fn paint_open_menu(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    index: usize,
    selected: ImageGenProvider,
    row: Rect,
) {
    let hovered = settings
        .hover_image_gen_provider_option
        .and_then(|(at, provider)| (at == index).then_some(provider));
    let pressed = match ui.pressed_button {
        Some(ButtonPressTarget::AgentSettings(AgentSettingsButton::ImageProviderOption {
            index: at,
            provider,
        })) if at == index => Some(provider),
        _ => None,
    };
    paint_provider_menu(cx, theme, row, selected, hovered, pressed);
}

fn paint_profile(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    index: usize,
    row: Rect,
    now_ms: u64,
) {
    let profile = &settings.image_gen_profiles[index];
    paint_profile_header(cx, theme, settings, ui, profile, index, row);
    if !is_editing_profile(settings, index) {
        return;
    }
    for field in image_gen_fields() {
        let line = profile_field_row_rect(row, profile_field_index(field));
        let input = profile_input_rect_for_ui(row, field);
        paint_profile_field(
            cx, theme, settings, ui, profile, index, field, line, input, now_ms,
        );
    }
    let btn = profile_test_btn_rect_for_ui(row);
    paint_settings_button(
        cx,
        theme,
        btn,
        t_settings(ui, "settings.images.test"),
        None,
        SettingsButton::Secondary,
        settings.hover_image_gen_profile_test == Some(index),
        pressed(ui, AgentSettingsButton::ImageProfileTest(index)),
    );
    let line = profile_field_row_rect(row, 1);
    paint_row_label(
        cx,
        theme,
        line,
        t_settings(ui, "builtin.provider"),
        None,
        profile_provider_rect_for_ui(row).size.x,
    );
    paint_select(
        cx,
        theme,
        profile_provider_rect_for_ui(row),
        profile.provider.label(),
        settings.image_gen_provider_menu_open == Some(index)
            || settings.hover_image_gen_profile_provider == Some(index),
        ui.button_pressed(ButtonPressTarget::AgentSettings(
            AgentSettingsButton::ImageProfileProvider(index),
        )),
    );
}

fn paint_profile_header(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    profile: &ImageGenProfile,
    index: usize,
    row: Rect,
) {
    let header = profile_header_rect_for_ui(row);
    let hovered = settings.hover_image_gen_profile_header == Some(index);
    let is_pressed = pressed(ui, AgentSettingsButton::ImageProfileHeader(index));
    if hovered || is_pressed {
        let wash = Rect::xywh(
            header.origin.x,
            header.origin.y + 3.0,
            header.size.x,
            header.size.y - 6.0,
        );
        paint_button_feedback_wash(cx.backend, theme, wash, 7.0, hovered, is_pressed);
    }
    let dot = profile_active_indicator_rect(row);
    if settings.active_image_gen_profile_id.as_deref() == Some(profile.id.as_str()) {
        cx.backend.fill_oval(dot, theme.primary);
        let check = 10.0;
        draw_icon(
            cx.backend,
            Icon::Check,
            Point2D::new(
                dot.origin.x + (dot.size.x - check) / 2.0,
                dot.origin.y + (dot.size.y - check) / 2.0,
            ),
            check,
            theme.primary_foreground,
            2.2,
        );
    } else {
        cx.backend.stroke_oval(dot, theme.muted_subtle, 1.5);
    }

    let at = profile_chevron_rect_for_ui(row);
    let mut left = at.origin.x - 10.0;
    if let Some(text) = test_status_text(ui, profile.test_status) {
        let ink = if profile.test_status == ImageTestStatus::Valid {
            theme.status_success
        } else if profile.test_status == ImageTestStatus::Invalid {
            theme.destructive
        } else {
            theme.muted_foreground
        };
        left -= measure_settings_text(cx, text, ROW_DESC_FONT, ROW_DESC_WEIGHT);
        paint_run(
            cx,
            text,
            ROW_DESC_FONT,
            ROW_DESC_WEIGHT,
            ink,
            Point2D::new(left, centered_text_baseline_y(header, ROW_DESC_FONT)),
        );
        left -= 10.0;
    }
    let provider = profile.provider.label();
    let named = !profile.name.trim().is_empty();
    if named {
        left -= measure_settings_text(cx, provider, ROW_DESC_FONT, ROW_DESC_WEIGHT);
        paint_run(
            cx,
            provider,
            ROW_DESC_FONT,
            ROW_DESC_WEIGHT,
            theme.muted_foreground,
            Point2D::new(left, centered_text_baseline_y(header, ROW_DESC_FONT)),
        );
    }
    paint_row_label_at(
        cx,
        theme,
        header,
        row.origin.x + PROFILE_TEXT_X,
        if named { &profile.name } else { provider },
        None,
        header.origin.x + header.size.x - left,
    );
    chevron(cx, theme, at.origin, is_editing_profile(settings, index));
    paint_icon_button(
        cx,
        theme,
        profile_remove_rect_for_ui(row),
        Icon::Trash,
        theme.muted_foreground,
        settings.hover_image_gen_profile_remove == Some(index),
        pressed(ui, AgentSettingsButton::ImageProfileRemove(index)),
    );
}
