use crate::theme::Theme;
use crate::widgets::text_input_backend::BaselineAdjustingBackend;
use crate::widgets::PaintCx;
use crate::Rect;
use jian_core::text_input::TextInputState;
use jian_widgets::components::text_input::TextInputView;
use jian_widgets::Tokens;

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_text_input_view_value(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    input: &TextInputState,
    rect: Rect,
    font_size: f32,
    pad_x: f32,
    text_baseline_y: f32,
    now_ms: u64,
) {
    // The "_value" variant always reads as focused with no placeholder — it
    // backs property-panel fields that only render while focused.
    paint_text_input_view_in_family(
        cx,
        theme,
        input,
        rect,
        font_size,
        pad_x,
        text_baseline_y,
        now_ms,
        "",
        true,
        None,
    );
}

/// [`paint_text_input_view_value`] at `font_weight`, so a value keeps its
/// weight and its place when the field takes the keyboard.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_text_input_view_value_weighted(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    input: &TextInputState,
    rect: Rect,
    font_size: f32,
    text_baseline_y: f32,
    now_ms: u64,
    font_weight: u16,
) {
    paint_text_input_view_styled(
        cx,
        theme,
        input,
        rect,
        font_size,
        0.0,
        text_baseline_y,
        now_ms,
        "",
        true,
        Some(crate::widgets::text_metrics::CHROME_FONT_FAMILY),
        Some(font_weight),
    );
}

/// [`paint_text_input_view_value`] in an explicit face — the focused
/// twin of a value painted in that face (the Fill/Stroke rows' mono hex),
/// so the text does not change font when the input gains focus.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_text_input_view_value_in_family(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    input: &TextInputState,
    rect: Rect,
    font_size: f32,
    pad_x: f32,
    text_baseline_y: f32,
    now_ms: u64,
    font_family: &str,
) {
    paint_text_input_view_in_family(
        cx,
        theme,
        input,
        rect,
        font_size,
        pad_x,
        text_baseline_y,
        now_ms,
        "",
        true,
        Some(font_family),
    );
}

/// Render a `TextInputView` for `input` inside `rect`, baselining the run at
/// `text_baseline_y`. Unlike `_value`, this exposes `placeholder` (drawn muted
/// when the buffer is empty) and `focused` (caret blinks only when true) — so
/// it serves search / filter boxes that must look right whether or not they
/// hold focus, on one unified caret implementation.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_text_input_view(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    input: &TextInputState,
    rect: Rect,
    font_size: f32,
    pad_x: f32,
    text_baseline_y: f32,
    now_ms: u64,
    placeholder: &str,
    focused: bool,
) {
    // Keep the field's widths, so a press-to-caret or IME caret resolved
    // without a backend (`text_input_measured`) reads the painted glyphs.
    crate::widgets::text_input_measured::measure_single_line(cx.backend, input, font_size);
    paint_text_input_view_in_family(
        cx,
        theme,
        input,
        rect,
        font_size,
        pad_x,
        text_baseline_y,
        now_ms,
        placeholder,
        focused,
        None,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_text_input_view_in_family(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    input: &TextInputState,
    rect: Rect,
    font_size: f32,
    pad_x: f32,
    text_baseline_y: f32,
    now_ms: u64,
    placeholder: &str,
    focused: bool,
    font_family: Option<&str>,
) {
    paint_text_input_view_styled(
        cx,
        theme,
        input,
        rect,
        font_size,
        pad_x,
        text_baseline_y,
        now_ms,
        placeholder,
        focused,
        font_family,
        None,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_text_input_view_styled(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    input: &TextInputState,
    rect: Rect,
    font_size: f32,
    pad_x: f32,
    text_baseline_y: f32,
    now_ms: u64,
    placeholder: &str,
    focused: bool,
    font_family: Option<&str>,
    font_weight: Option<u16>,
) {
    let resolved_pad_x = if pad_x <= 0.0 { f32::EPSILON } else { pad_x };
    let view = TextInputView {
        state: input,
        placeholder,
        focused,
        font_size,
        now_ms,
        pad_x: resolved_pad_x,
        baseline_delta_y: 0.0,
        mask: None,
    };
    let text_top_y = rect.origin.y + (rect.size.y - font_size) / 2.0;
    let mut backend = BaselineAdjustingBackend {
        inner: cx.backend,
        baseline_delta_y: text_baseline_y - text_top_y,
        font_family,
        font_weight,
    };
    view.paint(&mut backend, rect, &tokens_from_theme(theme));
}

fn tokens_from_theme(theme: &Theme) -> Tokens {
    crate::widgets::button::tokens_from_theme(theme)
}
