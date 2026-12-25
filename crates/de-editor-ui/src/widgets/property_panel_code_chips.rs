//! The Design view's closing "Code" section (#30), a title until it is
//! opened (#402): one chip per headline framework. A chip picks that
//! framework and opens the Code view, so the generated code is one click
//! from any selection without a tab strip.
//!
//! The action-rect walker and paint share one layout: [`chip_rects`] reads
//! the label widths paint measured.

use de_editor_core::codegen::Framework;

use crate::theme::Theme;
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::property_panel_code::framework::framework_tab_label;
use crate::widgets::property_panel_inputs::{
    pad_x, paint_section_disclosure, section_header_height, ROW_GAP,
};
use crate::widgets::text_metrics;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout};

/// The frameworks the design offers here; the Code view lists them all.
pub const CODE_CHIPS: [Framework; 4] = [
    Framework::React,
    Framework::Vue,
    Framework::Html,
    Framework::SwiftUi,
];

const CHIP_H: f32 = 26.0;
const CHIP_GAP: f32 = 6.0;
const CHIP_PAD_X: f32 = 8.0;
const CHIP_RADIUS: f32 = 6.0;
const CHIP_FONT: f32 = 12.0;
const CHIP_WEIGHT: u16 = 500;

/// The chips for a section whose top is `y`, left to right.
pub fn chip_rects(x0: f32, y: f32, width: f32) -> Vec<(Framework, Rect)> {
    chip_rects_with(x0, y, width, &mut LabelWidths::cached())
}

/// [`chip_rects`] through `widths`: paint passes a measuring pass.
fn chip_rects_with(
    x0: f32,
    y: f32,
    width: f32,
    widths: &mut LabelWidths<'_>,
) -> Vec<(Framework, Rect)> {
    let mut top = y + section_header_height();
    let right = x0 + width - pad_x();
    let mut x = x0 + pad_x();
    let mut out = Vec::with_capacity(CODE_CHIPS.len());
    for fw in CODE_CHIPS {
        let w = widths.chrome_weighted(framework_tab_label(fw), CHIP_FONT, CHIP_WEIGHT)
            + CHIP_PAD_X * 2.0;
        // A narrow panel wraps, so every framework stays reachable.
        if x + w > right && x > x0 + pad_x() {
            x = x0 + pad_x();
            top += CHIP_H + ROW_GAP;
        }
        out.push((fw, Rect::xywh(x, top, w, CHIP_H)));
        x += w + CHIP_GAP;
    }
    out
}

/// Paint the section; `current` is the Code view's framework, shown as
/// the filled chip. The last section, so it ends without a hairline.
#[allow(clippy::too_many_arguments)]
pub fn paint_code_chips_section(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    title: &str,
    open: bool,
    current: Framework,
    x: f32,
    y: f32,
    width: f32,
) {
    paint_section_disclosure(cx, theme, title, open, x, y, width);
    if !open {
        return;
    }
    let chips = chip_rects_with(x, y, width, &mut LabelWidths::measuring(&mut *cx.backend));
    for (fw, rect) in chips {
        let active = fw == current;
        if active {
            cx.backend.fill_round_rect(rect, CHIP_RADIUS, theme.muted);
        } else {
            cx.backend
                .stroke_round_rect(rect, CHIP_RADIUS, theme.border, 1.0);
        }
        let text = framework_tab_label(fw);
        let w = text_metrics::measure_chrome_weighted(cx.backend, text, CHIP_FONT, CHIP_WEIGHT);
        cx.backend.draw_text(
            &TextLayout::single_run(
                text,
                text_metrics::CHROME_FONT_FAMILY,
                CHIP_FONT,
                if active {
                    theme.foreground
                } else {
                    theme.muted_foreground
                }
                .to_jian(),
                Point2D::ZERO,
            )
            .with_font_weight(CHIP_WEIGHT),
            Point2D::new(
                rect.origin.x + (rect.size.x - w) / 2.0,
                jian_widgets::centered_text_baseline_y(rect, CHIP_FONT),
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_sit_under_the_title_left_to_right() {
        let chips = chip_rects(1168.0, 500.0, 272.0);
        assert_eq!(chips.len(), CODE_CHIPS.len());
        assert_eq!(chips[0].1.origin.y, 500.0 + section_header_height());
        assert!(chips
            .windows(2)
            .all(|w| w[0].1.origin.x + w[0].1.size.x < w[1].1.origin.x));
        let last = chips.last().unwrap().1;
        assert!(last.origin.x + last.size.x <= 1168.0 + 272.0 - pad_x());
    }

    #[test]
    fn a_narrow_panel_wraps_chips_rather_than_dropping_them() {
        let chips = chip_rects(0.0, 0.0, 160.0);
        assert_eq!(chips.len(), CODE_CHIPS.len());
        assert!(chips[3].1.origin.y > chips[0].1.origin.y);
        assert!(chips
            .iter()
            .all(|(_, r)| r.origin.x + r.size.x <= 160.0 - pad_x()));
    }
}
