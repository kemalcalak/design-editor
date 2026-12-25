//! The heading, the kind chips, the prompt composer (input + toolbar) and the size
//! menu that opens under its size chip.

use super::copy::{kind_label, placeholder, size_chip_label, size_glyph, size_name, tr};
use super::icons::draw_glyph;
use super::layout::{
    button_font, BUTTON_WEIGHT, HEADING_FONT, HEADING_WEIGHT, SIZE_CHIP_FONT, SIZE_CHIP_WEIGHT,
    SIZE_MENU_HEADER_H,
};
use super::model::paint_model_slot;
use super::paint::{baseline, caption, draw_text, draw_text_weighted};
use super::{fade, HomeLayout, HomeSurface, MONO, SANS};
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, RenderBackend};
use de_editor_core::{HomeFamily, HomeHit};
use jian_widgets::components::text_area::TextArea;
use jian_widgets::Tokens;

const INPUT_FONT: f32 = 15.0;
/// jian's TextArea pads y by 4; the rect shifts so text sits 16 px in.
const INPUT_PAD_Y: f32 = 12.0;
const INPUT_PAD_X: f32 = 19.0;
/// The composer card's corners.
const RADIUS: f32 = 18.0;

pub(super) fn paint_heading(surface: &HomeSurface<'_>, cx: &mut PaintCx<'_>, layout: &HomeLayout) {
    let rect = layout.heading;
    let heading = LabelWidths::measuring(cx.backend).fit(
        tr(surface.locale, "home.heading"),
        rect.size.x,
        HEADING_FONT,
        SANS,
        HEADING_WEIGHT,
    );
    draw_text_weighted(
        cx,
        &heading,
        SANS,
        HEADING_FONT,
        surface.palette.text,
        HEADING_WEIGHT,
        Point2D::new(rect.origin.x, baseline(rect, HEADING_FONT)),
    );
}

pub(super) fn paint_chips(surface: &HomeSurface<'_>, cx: &mut PaintCx<'_>, layout: &HomeLayout) {
    let p = surface.palette;
    let font = button_font(surface.ui.chrome_density.metrics());
    for (rect, family) in layout.chips.iter().copied().zip(HomeFamily::ALL) {
        let selected = surface.state.task == family;
        cx.backend
            .fill_round_rect(rect, 7.0, if selected { p.accent } else { p.control() });
        if surface.state.hover == Some(HomeHit::Kind(family)) {
            cx.backend.fill_round_rect(rect, 7.0, p.hover);
        }
        draw_text_weighted(
            cx,
            kind_label(surface.locale, family),
            SANS,
            font,
            if selected { p.on_accent } else { p.text },
            BUTTON_WEIGHT,
            Point2D::new(rect.origin.x + 10.0, baseline(rect, font)),
        );
    }
}

fn input_tokens(surface: &HomeSurface<'_>) -> Tokens {
    let p = surface.palette;
    let mut tokens = Tokens::light();
    tokens.foreground = p.text;
    tokens.muted_foreground = p.text_3;
    tokens.primary = p.accent;
    tokens.accent = fade(p.accent, 0.35);
    tokens
}

fn text_rect(input: Rect) -> Rect {
    Rect::xywh(
        input.origin.x,
        input.origin.y + INPUT_PAD_Y,
        input.size.x,
        input.size.y - INPUT_PAD_Y,
    )
}

pub(super) fn paint_composer(surface: &HomeSurface<'_>, cx: &mut PaintCx<'_>, layout: &HomeLayout) {
    let p = surface.palette;
    let composer = layout.composer;
    paint_shadow(cx, surface, composer, RADIUS, 0.35);
    cx.backend.fill_round_rect(composer, RADIUS, p.surface);
    cx.backend
        .stroke_round_rect(composer, RADIUS, p.border, 1.0);

    let text_area = TextArea {
        state: &surface.state.input,
        placeholder: placeholder(surface.locale, surface.state.task),
        focused: surface.state.visible
            && !surface.state.mcp_popover_open
            && !surface.ui.agent_settings_open,
        font_size: INPUT_FONT,
        now_ms: surface.now_ms,
        pad_x: INPUT_PAD_X,
        max_visible_lines: INPUT_VISIBLE_LINES,
    };
    // `draw_text` is baseline-relative but jian's TextArea positions glyph
    // runs from the line top, so every draw shifts down by the ascent —
    // the same wrapper the chat composer's input paints through.
    let mut backend = crate::widgets::text_input_backend::BaselineAdjustingBackend {
        inner: cx.backend,
        baseline_delta_y: INPUT_FONT,
        font_family: None,
        font_weight: None,
    };
    backend.save();
    backend.clip_rect(layout.input_box);
    text_area.paint(
        &mut backend,
        text_rect(layout.input_box),
        &input_tokens(surface),
    );
    backend.restore();

    paint_toolbar(surface, cx, layout);
}

fn paint_toolbar(surface: &HomeSurface<'_>, cx: &mut PaintCx<'_>, layout: &HomeLayout) {
    let p = surface.palette;
    let hover = surface.state.hover;

    let attach = layout.attach;
    if hover == Some(HomeHit::Attach) {
        cx.backend.fill_round_rect(attach, 7.0, p.subtle);
    }
    draw_icon(
        cx.backend,
        Icon::Plus,
        Point2D::new(attach.origin.x + 7.0, attach.origin.y + 7.0),
        16.0,
        p.text_2,
        1.75,
    );

    let chip = layout.size_chip;
    let size = surface.state.task_draft().size;
    cx.backend.fill_round_rect(chip, 7.0, p.control());
    if surface.state.size_menu_open || hover == Some(HomeHit::SizeChip) {
        cx.backend.fill_round_rect(chip, 7.0, p.hover);
    }
    draw_text_weighted(
        cx,
        &size_chip_label(surface.locale, size),
        SANS,
        SIZE_CHIP_FONT,
        p.text,
        SIZE_CHIP_WEIGHT,
        Point2D::new(chip.origin.x + 10.0, baseline(chip, SIZE_CHIP_FONT)),
    );
    draw_icon(
        cx.backend,
        Icon::ChevronDown,
        Point2D::new(
            chip.origin.x + chip.size.x - 20.0,
            chip.origin.y + (chip.size.y - 12.0) / 2.0,
        ),
        12.0,
        p.text_3,
        1.75,
    );

    // Staged attachments, as chips after the size chip while they fit.
    let mut x = chip.origin.x + chip.size.x + 8.0;
    let limit = layout.model_chip.origin.x - 8.0;
    for name in &surface.attachment_names {
        let label =
            crate::widgets::text_metrics::fit_in_family(cx.backend, name, 140.0, 11.0, SANS);
        let w = cx.backend.measure_text_family(&label, 11.0, SANS) + 30.0;
        if x + w > limit {
            break;
        }
        let rect = Rect::xywh(x, chip.origin.y, w, chip.size.y);
        cx.backend.fill_round_rect(rect, 7.0, p.control());
        draw_icon(
            cx.backend,
            Icon::Image,
            Point2D::new(
                rect.origin.x + 7.0,
                rect.origin.y + (rect.size.y - 12.0) / 2.0,
            ),
            12.0,
            p.text_3,
            1.6,
        );
        draw_text(
            cx,
            &label,
            SANS,
            11.0,
            p.text_2,
            Point2D::new(rect.origin.x + 23.0, baseline(rect, 11.0)),
        );
        x += w + 6.0;
    }

    paint_model_slot(surface, cx, layout.model_chip);

    let send = layout.send;
    let enabled = surface.usable_agent && !surface.state.draft.trim().is_empty();
    let hovered = hover == Some(HomeHit::Send);
    let fill = match (enabled, hovered) {
        (true, true) => fade(p.accent, 0.88),
        (true, false) => p.accent,
        (false, _) => p.control(),
    };
    cx.backend.fill_oval(send, fill);
    draw_icon(
        cx.backend,
        Icon::ArrowUp,
        Point2D::new(send.origin.x + 7.0, send.origin.y + 7.0),
        14.0,
        if enabled { p.on_accent } else { p.text_2 },
        2.0,
    );
}

pub(super) fn paint_size_menu(
    surface: &HomeSurface<'_>,
    cx: &mut PaintCx<'_>,
    layout: &HomeLayout,
) {
    let p = surface.palette;
    let menu = layout.size_menu;
    paint_popover_card(cx, surface, menu);
    let header_key = if surface.state.task == HomeFamily::Slides {
        "home.size.slideHeader"
    } else {
        "home.size.pageHeader"
    };
    caption(
        cx,
        surface,
        tr(surface.locale, header_key),
        menu.origin.x + 14.0,
        menu.origin.y + 6.0 + SIZE_MENU_HEADER_H - 8.0,
    );
    let current = surface.state.task_draft().size;
    for (rect, size) in layout
        .size_rows
        .iter()
        .copied()
        .zip(surface.state.task.sizes())
    {
        let selected = *size == current;
        let hovered = surface.state.hover == Some(HomeHit::SizeOption(*size));
        if selected || hovered {
            cx.backend.fill_round_rect(rect, 6.0, p.subtle);
        }
        let color = if selected { p.text } else { p.text_2 };
        draw_glyph(
            cx.backend,
            size_glyph(*size),
            Point2D::new(rect.origin.x + 8.0, rect.origin.y + 9.0),
            14.0,
            if selected { p.text } else { p.text_3 },
            1.6,
        );
        let name = size_name(surface.locale, *size);
        draw_text(
            cx,
            name,
            SANS,
            13.0,
            color,
            Point2D::new(rect.origin.x + 30.0, baseline(rect, 13.0)),
        );
        let name_w = cx.backend.measure_text_family(name, 13.0, SANS);
        draw_text(
            cx,
            size.detail(),
            MONO,
            11.0,
            p.text_3,
            Point2D::new(rect.origin.x + 38.0 + name_w, baseline(rect, 11.0)),
        );
        if selected {
            draw_icon(
                cx.backend,
                Icon::Check,
                Point2D::new(rect.origin.x + rect.size.x - 22.0, rect.origin.y + 9.0),
                14.0,
                p.accent,
                2.0,
            );
        }
    }
}

/// The floating card every Home popover sits on: a soft drop shadow,
/// `surface` fill and a hairline.
pub(super) fn paint_popover_card(cx: &mut PaintCx<'_>, surface: &HomeSurface<'_>, rect: Rect) {
    let p = surface.palette;
    paint_shadow(cx, surface, rect, 10.0, 0.35);
    cx.backend.fill_round_rect(rect, 10.0, p.surface);
    cx.backend.stroke_round_rect(rect, 10.0, p.border, 1.0);
}

/// A soft drop shadow under a card with corners of `radius`.
fn paint_shadow(
    cx: &mut PaintCx<'_>,
    surface: &HomeSurface<'_>,
    rect: Rect,
    radius: f32,
    strength: f32,
) {
    for (spread, alpha) in [(10.0, 0.25), (5.0, 0.45), (2.0, 0.7)] {
        cx.backend.fill_round_rect(
            Rect::xywh(
                rect.origin.x - spread / 2.0,
                rect.origin.y + spread / 2.0,
                rect.size.x + spread,
                rect.size.y + spread / 2.0,
            ),
            radius + spread / 2.0,
            fade(surface.palette.shadow, alpha * strength),
        );
    }
}

/// Copies of jian `TextArea` constants, which jian keeps private
/// (`jian_widgets::components::text_area`): the face it paints and measures
/// its text in, its line height (1.35 em) and the inset above the first
/// line. `the_ime_caret_is_where_the_text_area_paints_its_caret` paints a
/// real `TextArea` and fails if any of them drifts from jian.
pub(super) const INPUT_FAMILY: &str = "Inter";
const INPUT_LINE_H: f32 = INPUT_FONT * 1.35;
const TEXT_AREA_PAD_Y: f32 = 4.0;
/// Lines the composer shows before it scrolls (its `max_visible_lines`).
pub(super) const INPUT_VISIBLE_LINES: usize = 3;
/// The caret `TextArea` paints: 1.5 px wide, one font size plus 3 tall.
const CARET_W: f32 = 1.5;

/// The caret rect for the platform IME panel, where `TextArea` paints the
/// caret (#440): the input's lines are wrapped and the text before the
/// caret, plus the preedit before its own cursor, is measured through
/// `backend` in the face the input draws, on the caret's line among the
/// visible ones.
pub(super) fn caret_rect(
    surface: &HomeSurface<'_>,
    layout: &HomeLayout,
    backend: &mut dyn RenderBackend,
) -> Rect {
    use crate::widgets::text_metrics::measure_in_family;
    use jian_core::text_input::prev_char_boundary;
    let input = layout.input_box;
    let state = &surface.state.input;
    let text = state.text();
    let caret = prev_char_boundary(text, state.caret().min(text.len()));
    let content_w = (input.size.x - 2.0 * INPUT_PAD_X).max(0.0);
    let lines = TextArea::layout_lines(backend, text, INPUT_FONT, content_w);
    let last = lines.len() - 1;
    // A soft-wrapped line ends where the next starts; the caret there
    // belongs to the next line (as `TextArea` places it).
    let line_i = (0..lines.len())
        .find(|&i| {
            let line = &lines[i];
            let soft_wrapped = lines.get(i + 1).is_some_and(|next| next.start == line.end);
            caret >= line.start && (caret < line.end || (caret == line.end && !soft_wrapped))
        })
        .unwrap_or(last);
    let line = &lines[line_i];
    let rel = prev_char_boundary(
        &line.text,
        caret.saturating_sub(line.start).min(line.text.len()),
    );
    let mut before = measure_in_family(backend, &line.text[..rel], INPUT_FONT, INPUT_FAMILY);
    // The preedit is drawn at the caret; the caret sits at its cursor.
    if let Some(composition) = state.composition().filter(|c| !c.text.is_empty()) {
        let cursor = prev_char_boundary(
            &composition.text,
            composition.cursor.min(composition.text.len()),
        );
        let preedit = &composition.text[..cursor];
        before += measure_in_family(backend, preedit, INPUT_FONT, INPUT_FAMILY);
    }
    let first_visible = (line_i + 1).saturating_sub(INPUT_VISIBLE_LINES);
    let row = (line_i - first_visible) as f32;
    Rect::xywh(
        input.origin.x + INPUT_PAD_X + before,
        text_rect(input).origin.y + TEXT_AREA_PAD_Y + row * INPUT_LINE_H,
        CARET_W,
        INPUT_FONT + 3.0,
    )
}
