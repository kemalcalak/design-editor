//! Text-specific property section for the native right panel.

use crate::theme::Theme;
use crate::util::format_panel_number;
use crate::widgets::button::paint_button_feedback_wash;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::property_panel::{
    FontWeightChoice, NodeSnapshot, PropertyPanelAction, TextAlignValue, TextVerticalAlignValue,
};
use crate::widgets::property_panel_field::{Field, Lead};
use crate::widgets::property_panel_inputs::{
    column_gap, input_height, input_radius, pad_x, paint_dropdown, paint_section_divider,
    paint_section_label, row_columns, section_bottom, section_gap, section_header_height,
};
use crate::widgets::property_panel_sections::EditContext;
use crate::widgets::property_panel_typography::display_font_family;
use crate::widgets::text_metrics;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout};
use de_editor_core::PropertyFocus;

const FAMILY_ROW_GAP: f32 = 6.0;
const ALIGN_LABEL_H: f32 = 18.0;
/// Height of the small 行高 / 字间距 caption row painted above the
/// line-height / letter-spacing inputs (TS `text-[9px]` label row).
const LH_LS_LABEL_H: f32 = 14.0;

pub fn text_section_height() -> f32 {
    let button_h = input_height();
    section_header_height()
        + input_height()
        + FAMILY_ROW_GAP
        + input_height()
        + 6.0
        + LH_LS_LABEL_H
        + input_height()
        + 8.0
        + ALIGN_LABEL_H
        + button_h
        + 6.0
        + ALIGN_LABEL_H
        + button_h
        + section_bottom()
}

pub fn push_text_input_rects(
    rects: &mut Vec<(PropertyFocus, Rect)>,
    x0: f32,
    y: f32,
    usable_w: f32,
) {
    let half_w = (usable_w - column_gap()) / 2.0;
    let mut y = y + section_header_height() + input_height() + FAMILY_ROW_GAP;
    // Weight (left half) is now a dropdown (a ToggleFontWeightPicker
    // action rect), not a focusable input — only Font Size remains here.
    rects.push((
        PropertyFocus::FontSize,
        Rect {
            origin: Point2D::new(x0 + pad_x() + half_w + column_gap(), y),
            size: Point2D::new(half_w, input_height()),
        },
    ));
    // +LH_LS_LABEL_H to skip the 行高/字间距 caption row that paints
    // above the inputs (keeps hit-test aligned with paint).
    y += input_height() + 6.0 + LH_LS_LABEL_H;
    rects.push((
        PropertyFocus::LineHeight,
        Rect {
            origin: Point2D::new(x0 + pad_x(), y),
            size: Point2D::new(half_w, input_height()),
        },
    ));
    rects.push((
        PropertyFocus::LetterSpacing,
        Rect {
            origin: Point2D::new(x0 + pad_x() + half_w + column_gap(), y),
            size: Point2D::new(half_w, input_height()),
        },
    ));
}

pub fn text_action_rects(x0: f32, y: f32, usable_w: f32) -> Vec<(PropertyPanelAction, Rect)> {
    let mut out = Vec::new();
    let button_h = input_height();
    out.push((
        PropertyPanelAction::ToggleFontFamilyPicker,
        Rect {
            origin: Point2D::new(x0 + pad_x(), y + section_header_height()),
            size: Point2D::new(usable_w, input_height()),
        },
    ));
    // Weight dropdown trigger — left half of the weight/size row.
    let weight_row_y = y + section_header_height() + input_height() + FAMILY_ROW_GAP;
    let weight_half_w = (usable_w - column_gap()) / 2.0;
    out.push((
        PropertyPanelAction::ToggleFontWeightPicker,
        Rect {
            origin: Point2D::new(x0 + pad_x(), weight_row_y),
            size: Point2D::new(weight_half_w, input_height()),
        },
    ));
    let mut y = y
        + section_header_height()
        + input_height()
        + FAMILY_ROW_GAP
        + input_height()
        + 6.0
        // The 行高/字间距 caption row sits between the weight/size row and the
        // LH/LS inputs — paint_text_section + push_text_input_rects both
        // include it, so the align-row hit anchor must too (else the align
        // hit rects drift 14px above where they paint).
        + LH_LS_LABEL_H
        + input_height()
        + 8.0
        + ALIGN_LABEL_H;
    let h_buttons = [
        (PropertyPanelAction::SetTextAlign(TextAlignValue::Left), 0),
        (PropertyPanelAction::SetTextAlign(TextAlignValue::Center), 1),
        (PropertyPanelAction::SetTextAlign(TextAlignValue::Right), 2),
        (
            PropertyPanelAction::SetTextAlign(TextAlignValue::Justify),
            3,
        ),
    ];
    let h_w = usable_w / 4.0;
    for (action, i) in h_buttons {
        out.push((
            action,
            Rect {
                origin: Point2D::new(x0 + pad_x() + i as f32 * h_w, y),
                size: Point2D::new(h_w, button_h),
            },
        ));
    }
    y += button_h + 6.0 + ALIGN_LABEL_H;
    let v_buttons = [
        (
            PropertyPanelAction::SetTextVerticalAlign(TextVerticalAlignValue::Top),
            0,
        ),
        (
            PropertyPanelAction::SetTextVerticalAlign(TextVerticalAlignValue::Middle),
            1,
        ),
        (
            PropertyPanelAction::SetTextVerticalAlign(TextVerticalAlignValue::Bottom),
            2,
        ),
    ];
    let v_w = usable_w / 3.0;
    for (action, i) in v_buttons {
        out.push((
            action,
            Rect {
                origin: Point2D::new(x0 + pad_x() + i as f32 * v_w, y),
                size: Point2D::new(v_w, button_h),
            },
        ));
    }
    out
}

/// Dropdown rows for the weight picker — opens below the left-half
/// weight trigger of the weight/size row.
pub fn font_weight_picker_action_rects(
    x0: f32,
    y: f32,
    usable_w: f32,
) -> Vec<(PropertyPanelAction, Rect)> {
    // Full-width rows so the "number + name" labels (e.g. "800 Extra
    // Bold") fit; the trigger sits on the left half but a dropdown may
    // be wider than its trigger.
    let weight_y =
        y + section_header_height() + input_height() + FAMILY_ROW_GAP + input_height() + 4.0;
    FontWeightChoice::ALL
        .into_iter()
        .enumerate()
        .map(|(i, choice)| {
            (
                PropertyPanelAction::SetFontWeight(choice),
                Rect {
                    origin: Point2D::new(x0 + pad_x(), weight_y + i as f32 * 28.0),
                    size: Point2D::new(usable_w, 28.0),
                },
            )
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn paint_text_section(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    snapshot: &NodeSnapshot,
    edit: &EditContext<'_>,
    locale: de_editor_core::Locale,
    x: f32,
    y: f32,
    width: f32,
) -> f32 {
    let Some(text) = snapshot.text.as_ref() else {
        return y;
    };
    let mut y = paint_section_label(
        cx,
        theme,
        de_i18n::translate(locale, "text.typography"),
        x,
        y,
        width,
    );
    let usable_w = width - pad_x() * 2.0;
    let family_rect = Rect {
        origin: Point2D::new(x + pad_x(), y),
        size: Point2D::new(usable_w, input_height()),
    };
    cx.backend
        .fill_round_rect(family_rect, input_radius(), theme.muted);
    // The trigger shows the first family of the stack, painted in
    // that family (TS trigger: `style={{ fontFamily: value }}` +
    // `displayName(value)`).
    let family_name = display_font_family(&text.font_family);
    let family = TextLayout::single_run(
        family_name,
        family_name,
        12.0,
        (theme.foreground).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend.draw_text(
        &family,
        Point2D::new(
            family_rect.origin.x + 10.0,
            family_rect.origin.y + crate::widgets::property_panel_inputs::input_text_baseline(),
        ),
    );
    draw_icon(
        cx.backend,
        Icon::ChevronDown,
        Point2D::new(
            family_rect.origin.x + family_rect.size.x - 18.0,
            family_rect.origin.y + family_rect.size.y / 2.0 - 6.0,
        ),
        14.0,
        theme.muted_foreground,
        1.5,
    );
    y += input_height() + FAMILY_ROW_GAP;

    let half_w = (usable_w - column_gap()) / 2.0;
    // Weight dropdown trigger — named weight (粗体 / 常规 / …) + chevron,
    // mirroring the font-family trigger (TS Select parity).
    let weight_rect = Rect {
        origin: Point2D::new(x + pad_x(), y),
        size: Point2D::new(half_w, input_height()),
    };
    let weight = FontWeightChoice::nearest(text.font_weight).label_key();
    let weight = de_i18n::translate(locale, weight);
    paint_dropdown(cx, theme, weight_rect, weight);
    let font_size = format_panel_number(text.font_size);
    let size_rect = row_columns(x, y, width)[1];
    edit.paint_labeled(
        cx,
        theme,
        PropertyFocus::FontSize,
        size_rect,
        "S",
        &font_size,
        None,
    );
    y += input_height() + 6.0;

    // Caption row — 行高 (left) / 字间距 (right), small muted labels
    // above the inputs (TS `text-[9px] justify-between`).
    let captions = row_columns(x, y, width);
    for (column, key) in captions
        .iter()
        .zip(["text.lineHeight", "text.letterSpacing"])
    {
        let label = de_i18n::translate(locale, key);
        let caption = text_metrics::fit_chrome(cx.backend, label, column.size.x - 2.0, 9.0);
        let run = TextLayout::single_run(
            &caption,
            text_metrics::CHROME_FONT_FAMILY,
            9.0,
            theme.muted_foreground.to_jian(),
            Point2D::ZERO,
        );
        let at = Point2D::new(column.origin.x + 2.0, y + 10.0);
        cx.backend.draw_text(&run, at);
    }
    y += LH_LS_LABEL_H;

    let [line_rect, spacing_rect] = row_columns(x, y, width);
    let line_height = Field {
        rect: line_rect,
        lead: Lead::Glyph(Icon::LineHeight),
        value: &format_panel_number(text.line_height_percent),
        unit: Some("%"),
        tail: 0.0,
    };
    edit.paint(cx, theme, PropertyFocus::LineHeight, line_height);
    let letter_spacing = format_panel_number(text.letter_spacing);
    edit.paint_labeled(
        cx,
        theme,
        PropertyFocus::LetterSpacing,
        spacing_rect,
        "|A|",
        &letter_spacing,
        None,
    );
    y += input_height() + 8.0;

    y = paint_horizontal_align_row(cx, theme, locale, x, y, width, text.align);
    y = paint_vertical_align_row(cx, theme, locale, x, y + 6.0, width, text.vertical_align);
    y += section_bottom();
    paint_section_divider(cx, theme, x, y, width);
    y + section_gap()
}

// The font-family picker overlay (search + bundled/system groups)
// lives in `property_panel_typography.rs`.

#[allow(clippy::too_many_arguments)]
pub fn paint_font_weight_picker(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    panel_rect: Rect,
    visible: crate::widgets::property_panel_layout::VisibleSections,
    locale: de_editor_core::Locale,
    active_weight: u16,
    hover: Option<usize>,
    pressed: Option<usize>,
) {
    let Some((pop, rows)) = font_weight_picker_layout(panel_rect, visible) else {
        return;
    };
    cx.backend.fill_round_rect(pop, 8.0, theme.popover);
    cx.backend.stroke_round_rect(pop, 8.0, theme.border, 1.0);
    let active = FontWeightChoice::nearest(active_weight);
    for (i, (action, row)) in rows.into_iter().enumerate() {
        let PropertyPanelAction::SetFontWeight(choice) = action else {
            continue;
        };
        let is_active = choice == active;
        if is_active {
            cx.backend
                .fill_round_rect(row, 6.0, theme.row_selected_primary);
        } else if hover == Some(i) || pressed == Some(i) {
            paint_button_feedback_wash(
                cx.backend,
                theme,
                row,
                6.0,
                hover == Some(i),
                pressed == Some(i),
            );
        }
        // "number + name" — e.g. `400 Regular`, `800 Extra Bold`.
        let row_label = format!(
            "{}  {}",
            choice.numeric_label(),
            de_i18n::translate(locale, choice.label_key())
        );
        let label = TextLayout::single_run(
            &row_label,
            crate::widgets::text_metrics::CHROME_FONT_FAMILY,
            12.0,
            (if is_active {
                theme.primary
            } else {
                theme.foreground
            })
            .to_jian(),
            Point2D::new(0.0, 0.0),
        );
        cx.backend.draw_text(
            &label,
            Point2D::new(row.origin.x + 10.0, row.origin.y + 19.0),
        );
        if is_active {
            draw_icon(
                cx.backend,
                Icon::Check,
                Point2D::new(row.origin.x + row.size.x - 22.0, row.origin.y + 7.0),
                14.0,
                theme.primary,
                1.6,
            );
        }
    }
}

fn font_weight_picker_layout(
    panel_rect: Rect,
    visible: crate::widgets::property_panel_layout::VisibleSections,
) -> Option<(Rect, Vec<(PropertyPanelAction, Rect)>)> {
    let text_y = text_section_top(panel_rect, visible)?;
    let rows = font_weight_picker_action_rects(
        panel_rect.origin.x,
        text_y,
        panel_rect.size.x - pad_x() * 2.0,
    );
    let first = rows.first().map(|(_, rect)| *rect)?;
    let last = rows.last().map(|(_, rect)| *rect).unwrap_or(first);
    let popup = Rect {
        origin: Point2D::new(first.origin.x, first.origin.y - 6.0),
        size: Point2D::new(
            first.size.x,
            last.origin.y + last.size.y - first.origin.y + 12.0,
        ),
    };
    Some((popup, rows))
}

/// Full font-weight popup chrome, including the 6px padding above and
/// below its option rows. Shared with paint through
/// `font_weight_picker_layout`.
pub(crate) fn font_weight_picker_rect(
    panel_rect: Rect,
    visible: crate::widgets::property_panel_layout::VisibleSections,
) -> Option<Rect> {
    font_weight_picker_layout(panel_rect, visible).map(|(popup, _)| popup)
}

pub(crate) fn text_section_top(
    panel_rect: Rect,
    visible: crate::widgets::property_panel_layout::VisibleSections,
) -> Option<f32> {
    if !visible.text {
        return None;
    }
    Some(sections_top_before_text(panel_rect, visible))
}

/// Y of the slot where the Text section would start — the walk over
/// every section ABOVE it (also the anchor base for the image
/// section, which follows text in the section order).
pub(crate) fn sections_top_before_text(
    panel_rect: Rect,
    visible: crate::widgets::property_panel_layout::VisibleSections,
) -> f32 {
    // Only sections above Text matter here, so the data-driven ones
    // below it (fills, effects, interactions) can be empty.
    crate::widgets::property_panel_section_tops::section_tops(
        panel_rect.origin.y,
        visible,
        &[],
        &[],
        &crate::widgets::property_panel_interactions::InteractionSummary::default(),
    )
    .text
}

#[allow(clippy::too_many_arguments)]
fn paint_horizontal_align_row(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    locale: de_editor_core::Locale,
    x: f32,
    y: f32,
    width: f32,
    active: TextAlignValue,
) -> f32 {
    paint_align_row(
        cx,
        theme,
        locale,
        x,
        y,
        width,
        "text.horizontal",
        &H_ALIGN_SPECS,
        active,
    )
}

#[allow(clippy::too_many_arguments)]
fn paint_vertical_align_row(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    locale: de_editor_core::Locale,
    x: f32,
    y: f32,
    width: f32,
    active: TextVerticalAlignValue,
) -> f32 {
    paint_align_row(
        cx,
        theme,
        locale,
        x,
        y,
        width,
        "text.vertical",
        &V_ALIGN_SPECS,
        active,
    )
}

#[allow(clippy::too_many_arguments)]
fn paint_align_row<T: Copy + PartialEq>(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    locale: de_editor_core::Locale,
    x: f32,
    y: f32,
    width: f32,
    label_key: &'static str,
    specs: &[AlignButtonSpec<T>],
    active: T,
) -> f32 {
    let label = TextLayout::single_run(
        de_i18n::translate(locale, label_key),
        crate::widgets::text_metrics::CHROME_FONT_FAMILY,
        11.0,
        (theme.muted_foreground).to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend
        .draw_text(&label, Point2D::new(x + pad_x(), y + 13.0));
    let y = y + ALIGN_LABEL_H;
    let usable_w = width - pad_x() * 2.0;
    let rect = Rect::xywh(x + pad_x(), y, usable_w, input_height());
    let active = specs.iter().position(|s| s.value == active);
    crate::widgets::property_panel_segments::paint_icon_segments(
        cx,
        theme,
        rect,
        specs.iter().map(|spec| spec.icon),
        active,
    );
    y + input_height()
}

#[derive(Clone, Copy)]
struct AlignButtonSpec<T> {
    value: T,
    icon: Icon,
}

const H_ALIGN_SPECS: [AlignButtonSpec<TextAlignValue>; 4] = [
    AlignButtonSpec {
        value: TextAlignValue::Left,
        icon: Icon::AlignLeft,
    },
    AlignButtonSpec {
        value: TextAlignValue::Center,
        icon: Icon::AlignCenterH,
    },
    AlignButtonSpec {
        value: TextAlignValue::Right,
        icon: Icon::AlignRight,
    },
    AlignButtonSpec {
        value: TextAlignValue::Justify,
        icon: Icon::AlignCenterH,
    },
];

const V_ALIGN_SPECS: [AlignButtonSpec<TextVerticalAlignValue>; 3] = [
    AlignButtonSpec {
        value: TextVerticalAlignValue::Top,
        icon: Icon::AlignTop,
    },
    AlignButtonSpec {
        value: TextVerticalAlignValue::Middle,
        icon: Icon::AlignCenterV,
    },
    AlignButtonSpec {
        value: TextVerticalAlignValue::Bottom,
        icon: Icon::AlignBottom,
    },
];
