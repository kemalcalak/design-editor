//! The Images page's form parts: a labelled field, the provider select with
//! its list, and what a Test came back with.

use crate::theme::Theme;
use crate::widgets::agent_settings_caret::{paint_settings_input_view, settings_input_text};
use crate::widgets::agent_settings_controls::paint_field;
use crate::widgets::agent_settings_i18n::t as t_settings;
use crate::widgets::agent_settings_images::{
    profile_provider_menu_rect, profile_provider_option_rect_for_ui, test_status_text,
};
use crate::widgets::agent_settings_rows::{
    fit_text, measure_settings_text, paint_row_label, paint_run,
};
use crate::widgets::button::paint_button_feedback_wash;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};
use de_editor_core::agent_settings::{
    AgentSettings, ImageGenField, ImageGenProfile, ImageGenProvider, ImageSearchField,
    ImageTestStatus, SettingsFocus,
};
use de_editor_core::editor_ui_state::EditorUiState;
use jian_widgets::centered_text_baseline_y;

pub(super) const FIELD_FONT: f32 = 12.0;
pub(super) const FIELD_PAD_X: f32 = 10.0;
/// A stored secret is never shown, only that there is one.
const STORED_SECRET: &str = "••••••••";

/// A field with its live caret, its value, or its placeholder.
#[allow(clippy::too_many_arguments)]
fn paint_input(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    focus: SettingsFocus,
    input: Rect,
    value: &str,
    placeholder: &str,
    now_ms: u64,
) {
    let focused = settings.focus == Some(focus);
    paint_field(cx, theme, input, focused);
    let baseline = centered_text_baseline_y(input, FIELD_FONT);
    if focused {
        paint_settings_input_view(
            cx,
            theme,
            ui,
            input,
            FIELD_FONT,
            FIELD_PAD_X,
            baseline,
            now_ms,
            placeholder,
        );
        return;
    }
    let (text, ink) = if value.is_empty() {
        (placeholder, theme.muted_subtle)
    } else {
        (value, theme.foreground)
    };
    let text = fit_text(cx, text, input.size.x - 2.0 * FIELD_PAD_X, FIELD_FONT);
    paint_run(
        cx,
        &text,
        FIELD_FONT,
        400,
        ink,
        Point2D::new(input.origin.x + FIELD_PAD_X, baseline),
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_search_field(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    field: ImageSearchField,
    row: Rect,
    input: Rect,
    now_ms: u64,
) {
    let (label, placeholder, stored) = match field {
        ImageSearchField::ClientId => (
            "settings.images.clientId",
            "settings.images.clientIdPlaceholder",
            settings.openverse_client_id.as_str(),
        ),
        ImageSearchField::ClientSecret => (
            "settings.images.clientSecret",
            "settings.images.clientSecretPlaceholder",
            if settings.openverse_client_secret.is_empty() {
                ""
            } else {
                STORED_SECRET
            },
        ),
    };
    paint_row_label(cx, theme, row, t_settings(ui, label), None, input.size.x);
    paint_input(
        cx,
        theme,
        settings,
        ui,
        SettingsFocus::ImageSearch(field),
        input,
        stored,
        t_settings(ui, placeholder),
        now_ms,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_profile_field(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    settings: &AgentSettings,
    ui: &EditorUiState,
    profile: &ImageGenProfile,
    index: usize,
    field: ImageGenField,
    row: Rect,
    input: Rect,
    now_ms: u64,
) {
    let (label, stored) = match field {
        ImageGenField::Name => ("builtin.displayName", profile.name.as_str()),
        ImageGenField::ApiKey if profile.api_key.is_empty() => ("builtin.apiKey", ""),
        ImageGenField::ApiKey => ("builtin.apiKey", STORED_SECRET),
        ImageGenField::Model => ("builtin.model", profile.model.as_str()),
        ImageGenField::BaseUrl => (
            "builtin.baseUrl",
            profile.base_url.as_deref().unwrap_or_default(),
        ),
    };
    let focus = SettingsFocus::ImageGenProfile { index, field };
    let value = settings_input_text(settings, ui, focus, stored);
    let reserved = row.origin.x + row.size.x - input.origin.x;
    paint_row_label(cx, theme, row, t_settings(ui, label), None, reserved);
    paint_input(cx, theme, settings, ui, focus, input, value, "", now_ms);
}

/// What a Test came back with, left of its button.
pub(super) fn paint_test_status(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    ui: &EditorUiState,
    status: ImageTestStatus,
    btn: Rect,
) {
    let Some(text) = test_status_text(ui, status) else {
        return;
    };
    let ink = match status {
        ImageTestStatus::Valid => theme.status_success,
        ImageTestStatus::Invalid => theme.destructive,
        _ => theme.muted_foreground,
    };
    let w = measure_settings_text(cx, text, FIELD_FONT, 500);
    paint_run(
        cx,
        text,
        FIELD_FONT,
        500,
        ink,
        Point2D::new(
            btn.origin.x - 10.0 - w,
            centered_text_baseline_y(btn, FIELD_FONT),
        ),
    );
}

/// The provider list under the select of the profile at `row`.
pub(super) fn paint_provider_menu(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    row: Rect,
    selected: ImageGenProvider,
    hovered: Option<ImageGenProvider>,
    pressed: Option<ImageGenProvider>,
) {
    let menu = profile_provider_menu_rect(row);
    cx.backend.fill_round_rect(menu, 8.0, theme.popover);
    cx.backend.stroke_round_rect(menu, 8.0, theme.border, 1.0);
    for (index, provider) in ImageGenProvider::ALL.iter().enumerate() {
        let option = profile_provider_option_rect_for_ui(row, index);
        let fill = Rect::xywh(
            option.origin.x + 4.0,
            option.origin.y + 2.0,
            option.size.x - 8.0,
            option.size.y - 4.0,
        );
        if *provider == selected {
            cx.backend.fill_round_rect(fill, 5.0, theme.muted);
        }
        let (over, down) = (hovered == Some(*provider), pressed == Some(*provider));
        if over || down {
            paint_button_feedback_wash(cx.backend, theme, fill, 5.0, over, down);
        }
        paint_run(
            cx,
            provider.label(),
            FIELD_FONT,
            500,
            theme.foreground,
            Point2D::new(
                option.origin.x + FIELD_PAD_X,
                centered_text_baseline_y(option, FIELD_FONT),
            ),
        );
    }
}
