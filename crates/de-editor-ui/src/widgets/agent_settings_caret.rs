use crate::theme::Theme;
use crate::widgets::text_input_backend::BaselineAdjustingBackend;
use crate::widgets::PaintCx;
use crate::Rect;
use de_editor_core::agent_settings::{AgentSettings, SettingsFocus};
use de_editor_core::editor_ui_state::EditorUiState;
use jian_widgets::components::text_area::TextArea;
use jian_widgets::components::text_input::TextInputView;
use jian_widgets::Tokens;

/// The Agents tab's model editor fills its whole box (#26).
pub(super) fn model_text_area_rect(input: Rect) -> Rect {
    input
}

pub(super) fn model_text_font_size() -> f32 {
    crate::widgets::agent_settings_detail_chrome::VALUE_FONT
}

pub(super) fn model_text_pad_x() -> f32 {
    crate::widgets::agent_settings_detail_chrome::INPUT_PAD_X
}

pub(super) fn model_text_max_visible_lines() -> usize {
    4
}

/// Map a click/tap in the focused provider Model editor back to the source
/// byte offset using the same multiline layout and visible-line window as
/// paint. The chevron trigger is deliberately excluded from the text area.
pub(super) fn model_text_byte_offset_at(
    ui: &EditorUiState,
    input: Rect,
    point: crate::Point2D,
) -> Option<usize> {
    crate::widgets::text_input::multiline_byte_offset_at(
        &ui.settings_input,
        model_text_area_rect(input),
        point,
        model_text_font_size(),
        model_text_pad_x(),
        model_text_max_visible_lines(),
    )
}

fn detail_input_metrics() -> (f32, f32) {
    use crate::widgets::agent_settings_detail_chrome::{INPUT_PAD_X, VALUE_FONT};
    (VALUE_FONT, INPUT_PAD_X)
}

/// `(font_size, pad_x)` for the focused SINGLE-LINE settings input,
/// matching each surface's paint site. `None` marks a focus whose text is
/// not left-aligned single-line (`McpPort` centers its digits, the ACP
/// environment is multiline) — those keep the caret-at-end behavior
/// rather than risking a wrong mapping.
fn single_line_metrics(focus: SettingsFocus) -> Option<(f32, f32)> {
    use de_editor_core::agent_settings::BuiltinAgentField;
    match focus {
        // `agent_settings_detail_chrome` inputs (#26).
        SettingsFocus::BuiltinAgent { field, .. } | SettingsFocus::BuiltinAgentDraft(field) => {
            (field != BuiltinAgentField::Model).then_some(detail_input_metrics())
        }
        SettingsFocus::AcpAgent { field, .. } | SettingsFocus::AcpAgentDraft(field) => (field
            != de_editor_core::agent_settings::AcpAgentField::Env)
            .then_some(detail_input_metrics()),
        SettingsFocus::ImageSearch(_) | SettingsFocus::ImageGenProfile { .. } => Some((
            crate::widgets::agent_settings_images_parts::FIELD_FONT,
            crate::widgets::agent_settings_images_parts::FIELD_PAD_X,
        )),
        SettingsFocus::Nudge { .. } => Some((
            crate::widgets::agent_settings_controls::CONTROL_FONT,
            crate::widgets::agent_settings_controls::NUMBER_PAD_X,
        )),
        SettingsFocus::McpPort => None,
    }
}

/// Map a click/tap in the focused single-line settings input (API key,
/// display name, base URL, image credentials, …) back to a source byte
/// offset, mirroring [`model_text_byte_offset_at`] for the fields that the
/// shared single-line input view paints.
pub(super) fn single_line_text_byte_offset_at(
    ui: &EditorUiState,
    focus: SettingsFocus,
    input: Rect,
    point: crate::Point2D,
) -> Option<usize> {
    let (font_size, pad_x) = single_line_metrics(focus)?;
    crate::widgets::text_input::single_line_byte_offset_at(
        &ui.settings_input,
        input,
        point,
        font_size,
        pad_x,
    )
}

pub(super) fn settings_input_text<'a>(
    settings: &AgentSettings,
    ui: &'a EditorUiState,
    focus: SettingsFocus,
    fallback: &'a str,
) -> &'a str {
    if settings.focus == Some(focus) {
        ui.settings_input.text()
    } else {
        fallback
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_settings_input_view(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    ui: &EditorUiState,
    rect: Rect,
    font_size: f32,
    pad_x: f32,
    text_baseline_y: f32,
    now_ms: u64,
    placeholder: &str,
) {
    paint_settings_input_view_masked(
        cx,
        theme,
        ui,
        rect,
        font_size,
        pad_x,
        text_baseline_y,
        now_ms,
        placeholder,
        None,
    );
}

/// [`paint_settings_input_view`] with a display mask (the API key field
/// shows bullets until it is revealed). The mask keeps one display char
/// per source char, as `TextInputView` requires.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_settings_input_view_masked(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    ui: &EditorUiState,
    rect: Rect,
    font_size: f32,
    pad_x: f32,
    text_baseline_y: f32,
    now_ms: u64,
    placeholder: &str,
    mask: Option<&dyn Fn(&str) -> String>,
) {
    let view = TextInputView {
        state: &ui.settings_input,
        placeholder,
        focused: true,
        font_size,
        now_ms,
        pad_x,
        baseline_delta_y: 0.0,
        mask,
    };
    let text_top_y = rect.origin.y + (rect.size.y - font_size) / 2.0;
    let mut backend = BaselineAdjustingBackend {
        inner: cx.backend,
        baseline_delta_y: text_baseline_y - text_top_y,
        font_family: None,
        font_weight: None,
    };
    view.paint(&mut backend, rect, &tokens_from_theme(theme));
}

/// Multiline settings editor used by the built-in provider model list.
/// The shared `TextInputState` still owns selection/IME/caret state; this
/// view only changes wrapping and vertical presentation.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_settings_text_area(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    ui: &EditorUiState,
    rect: Rect,
    font_size: f32,
    pad_x: f32,
    now_ms: u64,
    placeholder: &str,
    max_visible_lines: usize,
) {
    let area = TextArea {
        state: &ui.settings_input,
        placeholder,
        focused: true,
        font_size,
        now_ms,
        pad_x,
        max_visible_lines,
    };
    let mut backend = BaselineAdjustingBackend {
        inner: cx.backend,
        baseline_delta_y: font_size,
        font_family: None,
        font_weight: None,
    };
    area.paint(&mut backend, rect, &tokens_from_theme(theme));
}

fn tokens_from_theme(theme: &Theme) -> Tokens {
    crate::widgets::button::tokens_from_theme(theme)
}
