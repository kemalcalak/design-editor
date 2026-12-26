//! The composer's draft text (#402): wrap, scrolled window, press-to-caret,
//! caret rect and paint, in the chrome face at the composer's own size.
//!
//! The pinned chat keeps jian's `TextArea` in Inter
//! (`ai_chat_input_text`); this one paints Manrope at weight 500, so its
//! wrap is measured in that face. Widths are summed per cluster and read
//! through [`LabelWidths`]: the host resolves the card's height, and with
//! it whether the draft still fits on one line, before paint runs, and both
//! have to break the same lines.

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use crate::widgets::ai_chat_chrome::{chat_label, label_baseline};
use crate::widgets::ai_chat_input_text::{caret_line_index, resolved_scroll, INPUT_MAX_LINES};
use crate::widgets::ai_chat_text_size;
use crate::widgets::chrome_density::metrics;
use crate::widgets::home_surface::HomePalette;
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::line_break::clusters;
use crate::widgets::{text_metrics, PaintCx};
use crate::{Color, Point2D, Rect, RenderBackend, TextLayout};
use de_editor_core::chat::ChatState;
use jian_core::text_input::prev_char_boundary;
use jian_widgets::components::text_area::{TextArea, TextLine};

pub(crate) const COMPOSER_TEXT_WEIGHT: u16 = 500;
/// jian's `TextArea` advance, so both chat inputs breathe alike.
const LINE_HEIGHT_MULT: f32 = 1.35;
const CARET_W: f32 = 1.5;
/// Wraps kept: the draft at its one-line and its stacked width, and the
/// same two from before the last keystroke.
const KEPT_WRAPS: usize = 4;

/// Size of the draft in the density and chat text size in effect.
pub(crate) fn text_size() -> f32 {
    metrics().composer_text_size + ai_chat_text_size::extra()
}

/// Height of one line of draft text at `size`.
pub(crate) fn line_height(size: f32) -> f32 {
    (size * LINE_HEIGHT_MULT).ceil()
}

type Wrap = Rc<[TextLine]>;

thread_local! {
    static WRAPS: RefCell<Vec<(u64, Wrap)>> = const { RefCell::new(Vec::new()) };
}

/// Width of `text`, cluster by cluster.
pub(crate) fn text_width(widths: &mut LabelWidths<'_>, text: &str, size: f32) -> f32 {
    clusters(text)
        .map(|(_, cluster)| widths.chrome_weighted(cluster, size, COMPOSER_TEXT_WEIGHT))
        .sum()
}

/// Whether `parts`, one after the other, stay on one line of `max_w`. Every
/// pointer move asks, so a long draft is only read up to where it overflows.
pub(crate) fn fits_line(
    widths: &mut LabelWidths<'_>,
    parts: &[&str],
    size: f32,
    max_w: f32,
) -> bool {
    if parts.iter().any(|part| part.contains('\n')) {
        return false;
    }
    let mut room = max_w;
    parts
        .iter()
        .flat_map(|part| clusters(part))
        .all(|(_, cluster)| {
            room -= widths.chrome_weighted(cluster, size, COMPOSER_TEXT_WEIGHT);
            room >= 0.0
        })
}

/// `text` broken into lines no wider than `max_w`.
pub(crate) fn wrap(widths: &mut LabelWidths<'_>, text: &str, size: f32, max_w: f32) -> Wrap {
    let mut hasher = DefaultHasher::new();
    (text, size.to_bits(), max_w.to_bits()).hash(&mut hasher);
    let key = hasher.finish();
    let kept = WRAPS.with_borrow(|wraps| {
        wraps
            .iter()
            .find(|(kept, _)| *kept == key)
            .map(|(_, lines)| lines.clone())
    });
    if let Some(lines) = kept {
        return lines;
    }
    // Only a measured wrap is worth keeping (see `LabelWidths::wrap`).
    let keep = widths.is_measuring();
    let lines: Wrap = TextArea::layout_lines(&mut ClusterMeasure(widths), text, size, max_w).into();
    if keep {
        WRAPS.with_borrow_mut(|wraps| {
            if wraps.len() >= KEPT_WRAPS {
                wraps.remove(0);
            }
            wraps.push((key, lines.clone()));
        });
    }
    lines
}

/// The draft laid out in its field: the lines and the window onto them.
pub(crate) struct ComposerText {
    lines: Wrap,
    size: f32,
    line_h: f32,
    /// The rows on show; every line outside it is scrolled away.
    band: Rect,
    pub(crate) scroll: f32,
    pub(crate) max_scroll: f32,
}

/// Rows a draft wrapped into `lines` shows before it scrolls.
pub(crate) fn visible_rows(lines: usize) -> usize {
    lines.clamp(1, INPUT_MAX_LINES)
}

impl ComposerText {
    /// Lay the draft of `chat` into `field`, whose height is a whole number
    /// of rows once the composer is stacked and the bar's height before.
    pub(crate) fn new(
        chat: &ChatState,
        field: Rect,
        size: f32,
        widths: &mut LabelWidths<'_>,
    ) -> Self {
        let line_h = line_height(size);
        let lines = wrap(widths, chat.input.text(), size, field.size.x);
        let rows = visible_rows(lines.len()).min(((field.size.y / line_h) as usize).max(1));
        let band_h = rows as f32 * line_h;
        let max_scroll = (lines.len().saturating_sub(rows)) as f32 * line_h;
        Self {
            scroll: resolved_scroll(chat, &lines, rows, max_scroll, line_h),
            max_scroll,
            band: Rect::xywh(
                field.origin.x,
                field.origin.y + (field.size.y - band_h) / 2.0,
                field.size.x,
                band_h,
            ),
            lines,
            size,
            line_h,
        }
    }

    fn line_rect(&self, index: usize) -> Rect {
        Rect::xywh(
            self.band.origin.x,
            self.band.origin.y - self.scroll + index as f32 * self.line_h,
            self.band.size.x,
            self.line_h,
        )
    }

    fn caret_line(&self, caret: usize) -> usize {
        caret_line_index(&self.lines, caret).unwrap_or(self.lines.len().saturating_sub(1))
    }

    /// The text before `caret` on the line it sits on.
    fn before_caret(&self, line: usize, caret: usize) -> &str {
        let line = &self.lines[line];
        &line.text[..prev_char_boundary(&line.text, caret.saturating_sub(line.start))]
    }

    /// Byte offset nearest to `point`.
    pub(crate) fn offset_at(&self, point: Point2D, widths: &mut LabelWidths<'_>) -> usize {
        let row = (point.y - self.band.origin.y + self.scroll) / self.line_h;
        let row = (row.max(0.0) as usize).min(self.lines.len().saturating_sub(1));
        self.offset_in_line(row, point.x - self.band.origin.x, widths)
    }

    fn offset_in_line(&self, line: usize, x: f32, widths: &mut LabelWidths<'_>) -> usize {
        let line = &self.lines[line];
        let mut left = 0.0;
        for (byte, cluster) in clusters(&line.text) {
            let width = widths.chrome_weighted(cluster, self.size, COMPOSER_TEXT_WEIGHT);
            if x < left + width / 2.0 {
                return line.start + byte;
            }
            left += width;
        }
        line.end
    }

    /// Where the caret goes one line up or down: the start or the end of
    /// the text past the first or last line, as in a browser textarea.
    pub(crate) fn offset_vertical(
        &self,
        chat: &ChatState,
        down: bool,
        widths: &mut LabelWidths<'_>,
    ) -> usize {
        let text = chat.input.text();
        let caret = prev_char_boundary(text, chat.input.caret());
        let line = self.caret_line(caret);
        let target = match (down, line) {
            (false, 0) => return 0,
            (false, line) => line - 1,
            (true, line) if line + 1 >= self.lines.len() => return text.len(),
            (true, line) => line + 1,
        };
        let x = text_width(widths, self.before_caret(line, caret), self.size);
        self.offset_in_line(target, x, widths)
    }

    /// The caret's box, kept inside the rows on show: the platform anchors
    /// the input method's candidate window to it.
    pub(crate) fn caret_rect(&self, chat: &ChatState, widths: &mut LabelWidths<'_>) -> Rect {
        let caret = prev_char_boundary(chat.input.text(), chat.input.caret());
        let line = self.caret_line(caret);
        let x = text_width(widths, self.before_caret(line, caret), self.size);
        let mut rect = self.caret_box(line, x);
        let bottom = self.band.origin.y + self.band.size.y - rect.size.y;
        rect.origin.y = rect.origin.y.clamp(self.band.origin.y, bottom);
        rect
    }

    fn caret_box(&self, line: usize, x: f32) -> Rect {
        let row = self.line_rect(line);
        let height = self.size + 2.0;
        Rect::xywh(
            row.origin.x + x,
            row.origin.y + (row.size.y - height) / 2.0,
            CARET_W,
            height,
        )
    }

    /// Paint the draft, or `placeholder` while there is none. Offsets inside
    /// a line are measured on the shaped run here, so the caret and the
    /// selection sit exactly on the glyphs.
    pub(crate) fn paint(
        &self,
        cx: &mut PaintCx<'_>,
        palette: &HomePalette,
        chat: &ChatState,
        placeholder: &str,
        now_ms: u64,
    ) {
        let input = &chat.input;
        let text = input.text();
        let caret = prev_char_boundary(text, input.caret());
        let caret_line = self.caret_line(caret);
        let composition = input.composition().filter(|c| !c.text.is_empty());
        let advance = |cx: &mut PaintCx<'_>, text: &str| {
            text_metrics::measure_chrome_weighted(cx.backend, text, self.size, COMPOSER_TEXT_WEIGHT)
        };
        let draw = |cx: &mut PaintCx<'_>, text: &str, x: f32, row: Rect, color: Color| {
            let baseline = label_baseline(row, self.size);
            chat_label(
                cx,
                text,
                self.size,
                color,
                COMPOSER_TEXT_WEIGHT,
                Point2D::new(x, baseline),
            );
        };
        cx.backend.save();
        // A hair wider than the rows, so an overhanging glyph and a caret at
        // the very end are not shaved.
        cx.backend.clip_rect(Rect::xywh(
            self.band.origin.x - 2.0,
            self.band.origin.y,
            self.band.size.x + 4.0,
            self.band.size.y,
        ));
        if text.is_empty() && composition.is_none() {
            let row = self.line_rect(0);
            draw(cx, placeholder, row.origin.x, row, palette.text_2);
        }
        let highlight = input.highlight_range();
        for (index, line) in self.lines.iter().enumerate() {
            let row = self.line_rect(index);
            if row.origin.y + row.size.y <= self.band.origin.y
                || row.origin.y >= self.band.origin.y + self.band.size.y
            {
                continue;
            }
            if let Some((from, to)) = highlight {
                let (from, to) = (from.max(line.start), to.min(line.end));
                if from < to {
                    let left = advance(cx, &line.text[..from - line.start]);
                    let right = advance(cx, &line.text[..to - line.start]);
                    cx.backend.fill_round_rect(
                        Rect::xywh(row.origin.x + left, row.origin.y, right - left, row.size.y),
                        3.0,
                        palette.accent.with_alpha(0.35),
                    );
                }
            }
            let Some(composition) = composition.filter(|_| index == caret_line) else {
                draw(cx, &line.text, row.origin.x, row, palette.text);
                continue;
            };
            // The preedit sits in the line at the caret, underlined.
            let before = self.before_caret(index, caret);
            let from = row.origin.x + advance(cx, before);
            let to = from + advance(cx, &composition.text).max(1.0);
            draw(cx, before, row.origin.x, row, palette.text);
            draw(cx, &composition.text, from, row, palette.text);
            draw(cx, &line.text[before.len()..], to, row, palette.text);
            let underline = row.origin.y + row.size.y - 1.0;
            cx.backend.stroke_line(
                Point2D::new(from, underline),
                Point2D::new(to, underline),
                palette.text,
                1.0,
            );
        }
        if chat.focused && highlight.is_none() && input.caret_visible(now_ms) {
            let mut x = advance(cx, self.before_caret(caret_line, caret));
            if let Some(composition) = composition {
                let cursor = prev_char_boundary(&composition.text, composition.cursor);
                x += advance(cx, &composition.text[..cursor]);
            }
            cx.backend
                .fill_rect(self.caret_box(caret_line, x), palette.accent);
        }
        cx.backend.restore();
    }
}

/// Answers jian's wrap with the composer's own widths. The wrap asks for a
/// width per growing prefix; the sum over kept clusters makes each of those
/// a few lookups instead of a shaped run.
struct ClusterMeasure<'a, 'w>(&'a mut LabelWidths<'w>);

impl RenderBackend for ClusterMeasure<'_, '_> {
    fn measure_text_weighted(&mut self, text: &str, size: f32, _: u16) -> f32 {
        text_width(self.0, text, size)
    }
    fn begin_frame(&mut self) {}
    fn end_frame(&mut self) {}
    fn fill_rect(&mut self, _: Rect, _: Color) {}
    fn stroke_rect(&mut self, _: Rect, _: Color, _: f32) {}
    fn draw_text(&mut self, _: &TextLayout, _: Point2D) {}
    fn clip_rect(&mut self, _: Rect) {}
    fn stroke_line(&mut self, _: Point2D, _: Point2D, _: Color, _: f32) {}
    fn fill_round_rect(&mut self, _: Rect, _: f32, _: Color) {}
    fn stroke_round_rect(&mut self, _: Rect, _: f32, _: Color, _: f32) {}
    fn stroke_svg_path(&mut self, _: &str, _: Point2D, _: f32, _: Color, _: f32) {}
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: Point2D) {}
    fn resize(&mut self, _: u32, _: u32) {}
    fn dpi_scale(&self) -> f32 {
        1.0
    }
}
