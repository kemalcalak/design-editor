//! Compact Effects rows + the Effects add-menu. A shader effect's row is
//! followed by its uniform rows and Code row (#164,
//! `property_panel_shader_body`).

use crate::theme::Theme;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel::{EffectKind, EffectSummary, PropertyPanelAction};
use crate::widgets::property_panel_inputs::{
    input_radius, pad_x, paint_section_end, paint_section_label_with_add,
};
use crate::widgets::property_panel_sections::{EditContext, PropertyLabels};
use crate::widgets::text_metrics;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout};
use de_editor_core::PropertyFocus;

/// One input-height row per effect (#83), like the Fill and Stroke rows.
pub fn effect_row_height() -> f32 {
    crate::widgets::property_panel_inputs::input_height()
}
pub const EFFECT_ROW_GAP: f32 = 6.0;

/// Height of one effect: its row plus, for a shader effect, the uniform
/// rows and the Code row. Every Effects walker steps by it.
pub fn effect_block_height(effect: &EffectSummary) -> f32 {
    effect_row_height()
        + EFFECT_ROW_GAP
        + effect
            .shader
            .as_ref()
            .map_or(0.0, crate::widgets::property_panel_shader_body::body_height)
}

/// Top of a shader effect's body, under its row at `row_y`.
pub fn effect_body_y(row_y: f32) -> f32 {
    row_y + effect_row_height() + EFFECT_ROW_GAP
}

#[derive(Debug, Clone, Copy)]
pub struct EffectRowRects {
    pub row: Rect,
    pub slider: Rect,
    pub value: Rect,
    pub eye: Rect,
    pub remove: Rect,
}

pub fn effect_row_rects(x: f32, y: f32, width: f32) -> EffectRowRects {
    let row = Rect::xywh(x + pad_x(), y, width - pad_x() * 2.0, effect_row_height());
    let action_size = 22.0;
    let action_y = y + (effect_row_height() - action_size) / 2.0;
    let remove = Rect::xywh(
        row.origin.x + row.size.x - action_size - 2.0,
        action_y,
        action_size,
        action_size,
    );
    let eye = Rect::xywh(
        remove.origin.x - action_size - 2.0,
        action_y,
        action_size,
        action_size,
    );
    let value = Rect::xywh(
        eye.origin.x - 42.0,
        y + 3.0,
        38.0,
        effect_row_height() - 6.0,
    );
    let slider_h = 16.0;
    // A narrow panel takes the room from the slider: its value is beside it
    // to read and type, and the effect's name is nowhere else.
    let slider_w = (row.size.x - 164.0).clamp(44.0, 54.0);
    let slider = Rect::xywh(
        value.origin.x - 4.0 - slider_w,
        y + (effect_row_height() - slider_h) / 2.0,
        slider_w,
        slider_h,
    );
    EffectRowRects {
        row,
        slider,
        value,
        eye,
        remove,
    }
}

pub fn slider_value(rect: Rect, x: f32) -> f32 {
    (((x - rect.origin.x) / rect.size.x).clamp(0.0, 1.0) * 100.0).round()
}

#[allow(clippy::too_many_arguments)]
pub fn paint_effects_section(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    labels: &PropertyLabels,
    effects: &[EffectSummary],
    edit: &EditContext<'_>,
    locale: de_editor_core::Locale,
    x: f32,
    y: f32,
    width: f32,
) -> f32 {
    let mut row_y = paint_section_label_with_add(cx, theme, labels.effects, x, y, width);
    {
        for (index, effect) in effects.iter().enumerate() {
            paint_effect_row(cx, theme, labels, effect, index, edit, x, row_y, width);
            if let Some(body) = effect.shader.as_ref() {
                crate::widgets::property_panel_shader_body::paint_body(
                    cx,
                    theme,
                    edit,
                    locale,
                    de_editor_core::ShaderTarget::Effect(index),
                    body,
                    x,
                    effect_body_y(row_y),
                    width,
                );
            }
            row_y += effect_block_height(effect);
        }
    }
    let height = crate::widgets::property_panel_layout::effects_section_height(effects);
    paint_section_end(cx, theme, x, y, width, height)
}

pub(crate) const EFFECT_ADD_MENU_ROWS: [(PropertyPanelAction, EffectKind); 5] = [
    (
        PropertyPanelAction::AddEffect(EffectKind::Shadow),
        EffectKind::Shadow,
    ),
    (
        PropertyPanelAction::AddEffect(EffectKind::InnerShadow),
        EffectKind::InnerShadow,
    ),
    (
        PropertyPanelAction::AddEffect(EffectKind::LayerBlur),
        EffectKind::LayerBlur,
    ),
    (
        PropertyPanelAction::AddEffect(EffectKind::BackgroundBlur),
        EffectKind::BackgroundBlur,
    ),
    (
        PropertyPanelAction::AddEffect(EffectKind::Shader),
        EffectKind::Shader,
    ),
];

pub(crate) const EFFECT_ADD_MENU_ROW_H: f32 = 30.0;
pub(crate) const EFFECT_ADD_MENU_W: f32 = 160.0;

pub(crate) fn effect_add_menu_rect(add_rect: Rect) -> Rect {
    let h = EFFECT_ADD_MENU_ROWS.len() as f32 * EFFECT_ADD_MENU_ROW_H + 8.0;
    let right = add_rect.origin.x + add_rect.size.x;
    Rect::xywh(
        right - EFFECT_ADD_MENU_W,
        add_rect.origin.y + add_rect.size.y,
        EFFECT_ADD_MENU_W,
        h,
    )
}

/// The add-menu's place in the panel: under the "+" when it fits in
/// `viewport`, else above it, so its last rows are never cut off.
pub(crate) fn effect_add_menu_rect_in(add_rect: Rect, viewport: Rect) -> Rect {
    let mut menu = effect_add_menu_rect(add_rect);
    let bottom = viewport.origin.y + viewport.size.y;
    if menu.origin.y + menu.size.y > bottom {
        let above = add_rect.origin.y - menu.size.y;
        menu.origin.y = if above >= viewport.origin.y {
            above
        } else {
            (bottom - menu.size.y).max(viewport.origin.y)
        };
    }
    menu
}

pub(crate) fn effect_add_menu_row_rects(menu: Rect) -> Vec<(PropertyPanelAction, Rect)> {
    EFFECT_ADD_MENU_ROWS
        .iter()
        .enumerate()
        .map(|(index, (action, _))| {
            (
                action.clone(),
                Rect::xywh(
                    menu.origin.x,
                    menu.origin.y + 4.0 + index as f32 * EFFECT_ADD_MENU_ROW_H,
                    menu.size.x,
                    EFFECT_ADD_MENU_ROW_H,
                ),
            )
        })
        .collect()
}

pub(crate) fn paint_effect_add_menu(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    labels: &PropertyLabels,
    menu: Rect,
    hover: Option<usize>,
) {
    cx.backend
        .fill_round_rect(menu, input_radius(), theme.popover);
    cx.backend
        .stroke_round_rect(menu, input_radius(), theme.border, 1.0);
    for (index, (_, kind)) in EFFECT_ADD_MENU_ROWS.iter().enumerate() {
        let row = Rect::xywh(
            menu.origin.x + 4.0,
            menu.origin.y + 4.0 + index as f32 * EFFECT_ADD_MENU_ROW_H,
            menu.size.x - 8.0,
            EFFECT_ADD_MENU_ROW_H,
        );
        if hover == Some(index) {
            cx.backend.fill_round_rect(row, 6.0, theme.muted);
        }
        let label = effect_label(labels, *kind);
        let text = TextLayout::single_run(
            label,
            crate::widgets::text_metrics::CHROME_FONT_FAMILY,
            12.0,
            theme.foreground.to_jian(),
            Point2D::new(0.0, 0.0),
        );
        cx.backend.draw_text(
            &text,
            Point2D::new(row.origin.x + 10.0, row.origin.y + 19.0),
        );
    }
}

fn effect_label(labels: &PropertyLabels, kind: EffectKind) -> &'static str {
    match kind {
        EffectKind::Shadow => labels.effects_add_shadow,
        EffectKind::InnerShadow => labels.effects_add_inner_shadow,
        EffectKind::LayerBlur => labels.effects_add_layer_blur,
        EffectKind::BackgroundBlur => labels.effects_add_background_blur,
        EffectKind::Shader => labels.effects_add_shader,
    }
}

fn effect_icon(kind: EffectKind) -> Icon {
    match kind {
        EffectKind::Shadow => Icon::Square,
        // An inset frame reads as the shadow falling inside the shape.
        EffectKind::InnerShadow => Icon::Frame,
        EffectKind::LayerBlur => Icon::Focus,
        EffectKind::BackgroundBlur => Icon::SquareRoundCorner,
        // A wand reads as a programmed effect.
        EffectKind::Shader => Icon::Wand2,
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_effect_row(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    labels: &PropertyLabels,
    effect: &EffectSummary,
    index: usize,
    edit: &EditContext<'_>,
    x: f32,
    y: f32,
    width: f32,
) {
    let rects = effect_row_rects(x, y, width);
    cx.backend
        .fill_round_rect(rects.row, input_radius(), theme.muted);
    let foreground = if effect.visible {
        theme.foreground
    } else {
        theme.muted_foreground
    };
    draw_icon(
        cx.backend,
        effect_icon(effect.kind),
        Point2D::new(
            rects.row.origin.x + 7.0,
            y + (effect_row_height() - 14.0) / 2.0,
        ),
        14.0,
        foreground,
        1.3,
    );
    let label = effect_label(labels, effect.kind);
    // A shader row has no amount controls, so its label runs to the eye.
    let label_end = if effect.kind.has_amount() {
        rects.slider.origin.x
    } else {
        rects.eye.origin.x
    };
    let max_label_w = (label_end - (rects.row.origin.x + 27.0) - 4.0).max(1.0);
    let measured = text_metrics::measure_chrome(cx.backend, label, 10.0).max(1.0);
    let label_size = (10.0 * max_label_w / measured).clamp(8.0, 10.0);
    // Below the minimum size the label still overflows into the slider,
    // so ellipsize what is left.
    let label = text_metrics::fit_chrome(cx.backend, label, max_label_w, label_size);
    let label_layout = TextLayout::single_run(
        &label,
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        label_size,
        foreground.to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend.draw_text(
        &label_layout,
        Point2D::new(
            rects.row.origin.x + 27.0,
            y + effect_row_height() / 2.0 + 4.0,
        ),
    );

    if effect.kind.has_amount() {
        paint_effect_amount(cx, theme, effect, index, edit, &rects, foreground);
    }
    paint_effect_actions(cx, theme, effect, &rects, foreground);
}

/// The amount slider and value input of a blur / shadow row.
fn paint_effect_amount(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    effect: &EffectSummary,
    index: usize,
    edit: &EditContext<'_>,
    rects: &EffectRowRects,
    foreground: crate::Color,
) {
    let value = effect.blur.clamp(0.0, 100.0);
    let track = Rect::xywh(
        rects.slider.origin.x,
        rects.row.origin.y + (rects.row.size.y - 4.0) / 2.0,
        rects.slider.size.x,
        4.0,
    );
    cx.backend.fill_round_rect(track, 2.0, theme.border);
    cx.backend.fill_round_rect(
        Rect::xywh(
            track.origin.x,
            track.origin.y,
            track.size.x * value / 100.0,
            4.0,
        ),
        2.0,
        theme.primary,
    );
    cx.backend.fill_oval(
        Rect::xywh(
            track.origin.x + track.size.x * value / 100.0 - 4.0,
            track.origin.y - 2.0,
            8.0,
            8.0,
        ),
        theme.primary_foreground,
    );

    let focus = PropertyFocus::EffectRadius(index);
    cx.backend
        .fill_round_rect(rects.value, 6.0, theme.background);
    cx.backend.stroke_round_rect(
        rects.value,
        6.0,
        if edit.focus == Some(focus) {
            theme.ring
        } else {
            theme.border
        },
        if edit.focus == Some(focus) { 1.5 } else { 1.0 },
    );
    let fallback = format!("{}", value.round() as i32);
    let text = edit.value_for(focus, &fallback);
    if !edit.paint_input_view_at(
        cx,
        theme,
        focus,
        rects.value,
        11.0,
        7.0,
        rects.value.origin.y + rects.value.size.y / 2.0 + 4.0,
    ) {
        let layout = TextLayout::single_run(
            text,
            crate::widgets::text_metrics::CHROME_FONT_FAMILY,
            11.0,
            foreground.to_jian(),
            Point2D::new(0.0, 0.0),
        );
        cx.backend.draw_text(
            &layout,
            Point2D::new(
                rects.value.origin.x + 7.0,
                rects.value.origin.y + rects.value.size.y / 2.0 + 4.0,
            ),
        );
    }
}

/// The eye toggle and remove button every row ends with.
fn paint_effect_actions(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    effect: &EffectSummary,
    rects: &EffectRowRects,
    foreground: crate::Color,
) {
    draw_icon(
        cx.backend,
        if effect.visible {
            Icon::Eye
        } else {
            Icon::EyeOff
        },
        Point2D::new(
            rects.eye.origin.x + (rects.eye.size.x - 16.0) / 2.0,
            rects.eye.origin.y + (rects.eye.size.y - 16.0) / 2.0,
        ),
        16.0,
        foreground,
        1.3,
    );
    draw_icon(
        cx.backend,
        Icon::Close,
        Point2D::new(
            rects.remove.origin.x + (rects.remove.size.x - 14.0) / 2.0,
            rects.remove.origin.y + (rects.remove.size.y - 14.0) / 2.0,
        ),
        14.0,
        theme.muted_foreground,
        1.3,
    );
}
