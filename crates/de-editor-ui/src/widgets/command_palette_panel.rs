//! Command palette / find layers (#395): a modal card near the top of the
//! window (#402: drawn as in the approved design). A search field, in find
//! mode a replace field with Replace all, the rows, and in find mode a
//! footer with the match summary and the key hints. The Commands rows stand
//! under group captions and show their chord key by key.
//!
//! Every string painted here is either a `&'static str` translation or
//! text the core formatted when the results changed, so a frame never
//! allocates for labels.

use crate::theme::Theme;
use crate::widgets::chrome_buttons::{fit_button_width, measure_button_labels};
use crate::widgets::command_palette_icons::{chord_keys, row_glyph};
use crate::widgets::editor_state_ext::{theme_for, translate};
use crate::widgets::home_surface::draw_glyph;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::text_metrics;
use crate::widgets::{LayoutBox, LayoutCx, PaintCx, Widget, WidgetId};
use crate::{Color, Point2D, Rect, TextLayout};
use de_editor_core::chrome_metrics::ChromeMetrics;
use de_editor_core::command_palette::{
    CommandPaletteState, PaletteField, PaletteGroup, PaletteHover, PaletteMode, PaletteRow,
};
use de_editor_core::{EditorState, EditorUiState};
use jian_core::text_input::TextInputState;
use jian_widgets::centered_text_baseline_y;

const REPLACE_HEIGHT: f32 = 44.0;
const EMPTY_HEIGHT: f32 = 44.0;
const FOOTER_HEIGHT: f32 = 30.0;
const RADIUS: f32 = 14.0;
const PAD: f32 = 16.0;
const ICON_SIZE: f32 = 16.0;
const SMALL_FONT: f32 = 11.0;
const BUTTON_HEIGHT: f32 = 28.0;
/// Top of the card as a share of the viewport height.
const TOP_RATIO: f32 = 120.0 / 900.0;
/// A row's fill, from the card's side, and its content, from the fill's.
const ROW_INSET: f32 = 6.0;
const ROW_PAD: f32 = 10.0;
const ROW_RADIUS: f32 = 8.0;
const ROW_ICON: f32 = 15.0;
const ROW_GAP: f32 = 10.0;
const DETAIL_FONT: f32 = 12.0;
const CAPTION_FONT: f32 = 11.5;
/// A key of a chord.
const KEY_SIZE: f32 = 18.0;
const KEY_PAD: f32 = 4.0;
const KEY_GAP: f32 = 3.0;

/// What a press landed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandPaletteHit {
    Query,
    Replace,
    ReplaceAll,
    Row(usize),
    /// On the card but on no control.
    Inside,
    /// On the scrim: closes the palette.
    Outside,
}

pub struct CommandPalettePanel<'a> {
    id: WidgetId,
    theme: Theme,
    ui: &'a EditorUiState,
    palette: &'a CommandPaletteState,
}

impl<'a> CommandPalettePanel<'a> {
    /// `None` while the palette is closed.
    pub fn for_editor(state: &'a EditorState) -> Option<Self> {
        let ui = &state.editor_ui;
        Some(Self {
            id: WidgetId::new(5495),
            theme: theme_for(ui),
            palette: ui.command_palette.as_ref()?,
            ui,
        })
    }

    fn metrics(&self) -> &'static ChromeMetrics {
        self.ui.chrome_density.metrics()
    }

    fn finding(&self) -> bool {
        self.palette.mode == PaletteMode::FindLayers
    }

    fn replace_height(&self) -> f32 {
        if self.finding() {
            REPLACE_HEIGHT
        } else {
            0.0
        }
    }

    fn rows_viewport_height(&self) -> f32 {
        if self.palette.rows.is_empty() {
            return EMPTY_HEIGHT;
        }
        self.palette.list_window(self.metrics())
    }

    fn height(&self) -> f32 {
        self.metrics().palette_input_height
            + self.replace_height()
            + self.rows_viewport_height()
            + self.footer_height()
    }

    /// Only Find layers has something to say there.
    fn footer_height(&self) -> f32 {
        if self.finding() {
            FOOTER_HEIGHT
        } else {
            0.0
        }
    }

    /// Centred horizontally, near the top, clamped below the window strip.
    pub fn rect(&self, viewport_w: f32, viewport_h: f32) -> Rect {
        let width = self
            .metrics()
            .palette_width
            .min((viewport_w - 32.0).max(320.0));
        let height = self.height();
        let top = (viewport_h * TOP_RATIO)
            .min((viewport_h - height - 16.0).max(0.0))
            .max(crate::widgets::WINDOW_STRIP_H + 16.0);
        Rect {
            origin: Point2D::new(((viewport_w - width) / 2.0).max(0.0), top),
            size: Point2D::new(width, height),
        }
    }

    pub fn query_rect(&self, panel: Rect) -> Rect {
        Rect {
            origin: panel.origin,
            size: Point2D::new(panel.size.x, self.metrics().palette_input_height),
        }
    }

    pub fn replace_rect(&self, panel: Rect) -> Option<Rect> {
        self.finding().then(|| Rect {
            origin: Point2D::new(
                panel.origin.x,
                panel.origin.y + self.metrics().palette_input_height,
            ),
            size: Point2D::new(panel.size.x, REPLACE_HEIGHT),
        })
    }

    fn replace_all_label(&self) -> &'static str {
        translate(self.ui, "palette.replaceAll")
    }

    pub fn replace_all_rect(&self, panel: Rect) -> Option<Rect> {
        let row = self.replace_rect(panel)?;
        let width = fit_button_width(self.replace_all_label(), 12.0);
        Some(Rect {
            origin: Point2D::new(
                row.origin.x + row.size.x - PAD - width,
                row.origin.y + (REPLACE_HEIGHT - BUTTON_HEIGHT) / 2.0,
            ),
            size: Point2D::new(width, BUTTON_HEIGHT),
        })
    }

    pub fn rows_rect(&self, panel: Rect) -> Rect {
        Rect {
            origin: Point2D::new(
                panel.origin.x,
                panel.origin.y + self.metrics().palette_input_height + self.replace_height(),
            ),
            size: Point2D::new(panel.size.x, self.rows_viewport_height()),
        }
    }

    pub fn max_rows_scroll(&self) -> f32 {
        let m = self.metrics();
        (self.palette.list_height(m) - self.palette.list_window(m)).max(0.0)
    }

    fn scroll(&self) -> f32 {
        self.palette
            .scroll
            .offset
            .clamp(0.0, self.max_rows_scroll())
    }

    /// The full-width band of row `index`, its caption not included.
    pub fn row_rect(&self, panel: Rect, index: usize) -> Rect {
        let rows = self.rows_rect(panel);
        Rect {
            origin: Point2D::new(
                rows.origin.x,
                rows.origin.y + self.palette.row_top(index, self.metrics()) - self.scroll(),
            ),
            size: Point2D::new(rows.size.x, self.metrics().palette_row_height),
        }
    }

    pub fn hit_test(&self, panel: Rect, point: Point2D) -> CommandPaletteHit {
        if !panel.contains(point) {
            return CommandPaletteHit::Outside;
        }
        if self.query_rect(panel).contains(point) {
            return CommandPaletteHit::Query;
        }
        if self
            .replace_all_rect(panel)
            .is_some_and(|rect| rect.contains(point))
        {
            return CommandPaletteHit::ReplaceAll;
        }
        if self
            .replace_rect(panel)
            .is_some_and(|rect| rect.contains(point))
        {
            return CommandPaletteHit::Replace;
        }
        let rows = self.rows_rect(panel);
        if rows.contains(point) {
            let over = |&index: &usize| self.row_rect(panel, index).contains(point);
            if let Some(index) = (0..self.palette.rows.len()).find(over) {
                return CommandPaletteHit::Row(index);
            }
        }
        CommandPaletteHit::Inside
    }

    pub fn hover_at(&self, panel: Rect, point: Point2D) -> Option<PaletteHover> {
        match self.hit_test(panel, point) {
            CommandPaletteHit::Row(index) => Some(PaletteHover::Row(index)),
            CommandPaletteHit::ReplaceAll => Some(PaletteHover::ReplaceAll),
            _ => None,
        }
    }
}

fn paint_text(
    cx: &mut PaintCx<'_>,
    text: &str,
    origin: Point2D,
    size: f32,
    weight: u16,
    color: Color,
) {
    let layout = TextLayout::single_run(
        text,
        text_metrics::CHROME_FONT_FAMILY,
        size,
        color.to_jian(),
        Point2D::new(0.0, 0.0),
    )
    .with_font_weight(weight);
    cx.backend.draw_text(&layout, origin);
}

/// Text clipped to `clip`, vertically centred in it.
fn paint_clipped(cx: &mut PaintCx<'_>, clip: Rect, text: &str, size: f32, color: Color) {
    if clip.size.x <= 0.0 {
        return;
    }
    cx.backend.save();
    cx.backend.clip_rect(clip);
    paint_text(
        cx,
        text,
        Point2D::new(clip.origin.x, centered_text_baseline_y(clip, size)),
        size,
        400,
        color,
    );
    cx.backend.restore();
}

impl CommandPalettePanel<'_> {
    /// One text field: selection wash, text or placeholder, blinking caret.
    #[allow(clippy::too_many_arguments)]
    fn paint_field(
        &self,
        cx: &mut PaintCx<'_>,
        area: Rect,
        input: &TextInputState,
        placeholder: &'static str,
        focused: bool,
        font: f32,
        now_ms: u64,
    ) {
        let theme = &self.theme;
        let text = input.text();
        if text.is_empty() {
            paint_clipped(cx, area, placeholder, font, theme.muted_foreground);
        } else {
            if focused {
                let (start, end) = input.selection().ordered();
                if start != end {
                    let prefix = text.get(..start).unwrap_or("");
                    let selected = text.get(start..end).unwrap_or("");
                    let x = area.origin.x + text_metrics::measure_chrome(cx.backend, prefix, font);
                    let w = text_metrics::measure_chrome(cx.backend, selected, font);
                    cx.backend.fill_rect(
                        Rect {
                            origin: Point2D::new(
                                x,
                                area.origin.y + (area.size.y - font - 6.0) / 2.0,
                            ),
                            size: Point2D::new(w, font + 6.0),
                        },
                        theme.row_selected,
                    );
                }
            }
            paint_clipped(cx, area, text, font, theme.foreground);
        }
        if focused && input.caret_visible(now_ms) {
            let caret = input.caret().min(text.len());
            let prefix = text.get(..caret).unwrap_or(text);
            let x = area.origin.x + text_metrics::measure_chrome(cx.backend, prefix, font);
            cx.backend.fill_rect(
                Rect {
                    origin: Point2D::new(
                        x.min(area.origin.x + area.size.x),
                        area.origin.y + (area.size.y - font - 2.0) / 2.0,
                    ),
                    size: Point2D::new(1.5, font + 2.0),
                },
                theme.primary,
            );
        }
    }

    /// `keys` as chips ending at `right`; returns where they start.
    fn paint_keys<'k>(
        &self,
        cx: &mut PaintCx<'_>,
        keys: impl Iterator<Item = &'k str> + Clone,
        right: f32,
        row: Rect,
    ) -> f32 {
        let family = text_metrics::CHROME_FONT_FAMILY;
        let chip = |cx: &mut PaintCx<'_>, key: &str| {
            let text = LabelWidths::measuring(cx.backend).styled(key, SMALL_FONT, family, 600);
            (text, (text + 2.0 * KEY_PAD).max(KEY_SIZE))
        };
        let mut width = -KEY_GAP;
        for key in keys.clone() {
            width += chip(cx, key).1 + KEY_GAP;
        }
        if width <= 0.0 {
            return right;
        }
        let left = right - width;
        let mut x = left;
        for key in keys {
            let (text, w) = chip(cx, key);
            let rect = Rect::xywh(x, row.origin.y + (row.size.y - KEY_SIZE) / 2.0, w, KEY_SIZE);
            cx.backend.fill_round_rect(rect, 5.0, self.theme.border);
            paint_text(
                cx,
                key,
                Point2D::new(
                    x + (w - text) / 2.0,
                    centered_text_baseline_y(rect, SMALL_FONT),
                ),
                SMALL_FONT,
                600,
                self.theme.foreground,
            );
            x += w + KEY_GAP;
        }
        left
    }

    /// What ends the row: a command's chord as keys, a match's page as text.
    /// Returns where the text before it has to stop.
    fn paint_trailing(
        &self,
        cx: &mut PaintCx<'_>,
        row: &PaletteRow,
        right: f32,
        rect: Rect,
    ) -> f32 {
        if row.trailing.is_empty() {
            return right;
        }
        if !self.finding() {
            return self.paint_keys(cx, chord_keys(&row.trailing), right, rect) - ROW_GAP;
        }
        let family = text_metrics::CHROME_FONT_FAMILY;
        let mut widths = LabelWidths::measuring(cx.backend);
        let page = widths.fit(&row.trailing, rect.size.x / 3.0, SMALL_FONT, family, 500);
        let left = right - widths.styled(&page, SMALL_FONT, family, 500);
        let origin = Point2D::new(left, centered_text_baseline_y(rect, SMALL_FONT));
        paint_text(
            cx,
            &page,
            origin,
            SMALL_FONT,
            500,
            self.theme.muted_foreground,
        );
        left - ROW_PAD
    }

    fn paint_row(&self, cx: &mut PaintCx<'_>, rect: Rect, index: usize) {
        let Some(row) = self.palette.rows.get(index) else {
            return;
        };
        let theme = &self.theme;
        let m = self.metrics();
        let family = text_metrics::CHROME_FONT_FAMILY;
        if self.palette.starts_group(index) {
            let caption = row
                .group
                .map_or("", |group| translate(self.ui, group.label_key()));
            // Low in its band: the caption belongs to the rows under it.
            let band = Rect::xywh(
                rect.origin.x,
                rect.origin.y - m.palette_group_height + 5.0,
                rect.size.x,
                m.palette_group_height - 5.0,
            );
            paint_text(
                cx,
                caption,
                Point2D::new(
                    rect.origin.x + ROW_INSET + ROW_PAD,
                    centered_text_baseline_y(band, CAPTION_FONT),
                ),
                CAPTION_FONT,
                600,
                theme.muted_foreground,
            );
        }
        let fill = Rect::xywh(
            rect.origin.x + ROW_INSET,
            rect.origin.y,
            rect.size.x - 2.0 * ROW_INSET,
            rect.size.y,
        );
        let highlighted = index == self.palette.highlighted;
        if highlighted {
            cx.backend.fill_round_rect(fill, ROW_RADIUS, theme.muted);
        } else if self.palette.hover == Some(PaletteHover::Row(index)) {
            cx.backend
                .fill_round_rect(fill, ROW_RADIUS, theme.button_hover);
        }
        let (weight, icon) = if highlighted {
            (600, theme.foreground)
        } else {
            (500, theme.muted_foreground)
        };
        let left = fill.origin.x + ROW_PAD;
        draw_glyph(
            cx.backend,
            row_glyph(&row.item),
            Point2D::new(left, rect.origin.y + (rect.size.y - ROW_ICON) / 2.0),
            ROW_ICON,
            icon,
            1.75,
        );
        let right = self.paint_trailing(cx, row, fill.origin.x + fill.size.x - ROW_PAD, rect);
        let mut x = left + ROW_ICON + ROW_GAP;
        let baseline = centered_text_baseline_y(rect, m.palette_row_size);
        let mut widths = LabelWidths::measuring(cx.backend);
        let label = widths.fit(&row.label, right - x, m.palette_row_size, family, weight);
        let label_width = widths.styled(&label, m.palette_row_size, family, weight);
        paint_text(
            cx,
            &label,
            Point2D::new(x, baseline),
            m.palette_row_size,
            weight,
            theme.foreground,
        );
        x += label_width + ROW_GAP;
        // A selection command names the selection once: on the row it would
        // run from. Room for a word at least, or nothing.
        let repeats = row.group == Some(PaletteGroup::Selection) && !highlighted;
        if row.secondary.is_empty() || repeats || right - x < 24.0 {
            return;
        }
        let detail = LabelWidths::measuring(cx.backend).fit(
            &row.secondary,
            right - x,
            DETAIL_FONT,
            family,
            500,
        );
        paint_text(
            cx,
            &detail,
            Point2D::new(x, baseline),
            DETAIL_FONT,
            500,
            theme.muted_foreground,
        );
    }

    /// Paint with the editor clock so the focused field's caret blinks.
    pub fn paint_at(&self, cx: &mut PaintCx<'_>, panel: Rect, now_ms: u64) {
        measure_button_labels(cx.backend, 12.0, &[self.replace_all_label()]);
        let theme = &self.theme;
        let input_font = self.metrics().palette_input_size;
        let row_font = self.metrics().palette_row_size;
        cx.backend.fill_round_rect(panel, RADIUS, theme.popover);
        cx.backend
            .stroke_round_rect(panel, RADIUS, theme.border, 1.0);

        let query = self.query_rect(panel);
        draw_icon(
            cx.backend,
            Icon::Search,
            Point2D::new(
                query.origin.x + PAD,
                query.origin.y + (query.size.y - ICON_SIZE) / 2.0,
            ),
            ICON_SIZE,
            theme.muted_foreground,
            2.0,
        );
        let text_x = query.origin.x + PAD + ICON_SIZE + 10.0;
        let escape = self.paint_keys(
            cx,
            std::iter::once("esc"),
            query.origin.x + query.size.x - 12.0,
            query,
        );
        let placeholder = if self.finding() {
            "palette.findPlaceholder"
        } else {
            "palette.placeholder"
        };
        self.paint_field(
            cx,
            Rect {
                origin: Point2D::new(text_x, query.origin.y),
                size: Point2D::new((escape - 10.0 - text_x).max(0.0), query.size.y),
            },
            &self.palette.input,
            translate(self.ui, placeholder),
            self.palette.field == PaletteField::Query,
            input_font,
            now_ms,
        );
        let divider = |cx: &mut PaintCx<'_>, y: f32| {
            cx.backend.fill_rect(
                Rect {
                    origin: Point2D::new(panel.origin.x, y),
                    size: Point2D::new(panel.size.x, 1.0),
                },
                theme.border,
            );
        };
        divider(cx, query.origin.y + query.size.y - 1.0);

        if let (Some(row), Some(button)) = (self.replace_rect(panel), self.replace_all_rect(panel))
        {
            let field = Rect {
                origin: Point2D::new(text_x, row.origin.y),
                size: Point2D::new((button.origin.x - 12.0 - text_x).max(0.0), REPLACE_HEIGHT),
            };
            self.paint_field(
                cx,
                field,
                &self.palette.replace,
                translate(self.ui, "palette.replacePlaceholder"),
                self.palette.field == PaletteField::Replace,
                row_font,
                now_ms,
            );
            let hovered = self.palette.hover == Some(PaletteHover::ReplaceAll);
            if hovered {
                cx.backend.fill_round_rect(button, 7.0, theme.accent);
            }
            cx.backend.stroke_round_rect(button, 7.0, theme.border, 1.0);
            let label = self.replace_all_label();
            let width = text_metrics::measure_chrome(cx.backend, label, 12.0);
            paint_text(
                cx,
                label,
                Point2D::new(
                    button.origin.x + (button.size.x - width) / 2.0,
                    centered_text_baseline_y(button, 12.0),
                ),
                12.0,
                500,
                theme.foreground,
            );
            divider(cx, row.origin.y + REPLACE_HEIGHT);
        }

        let rows = self.rows_rect(panel);
        if self.palette.rows.is_empty() {
            let empty = if self.finding() && self.palette.input.text().trim().is_empty() {
                ""
            } else {
                translate(self.ui, "palette.noResults")
            };
            paint_text(
                cx,
                empty,
                Point2D::new(
                    rows.origin.x + PAD,
                    centered_text_baseline_y(rows, row_font),
                ),
                row_font,
                400,
                theme.muted_foreground,
            );
        } else {
            cx.backend.save();
            cx.backend.clip_rect(rows);
            let bottom = rows.origin.y + rows.size.y;
            for index in 0..self.palette.rows.len() {
                let row = self.row_rect(panel, index);
                // With the caption over the first of a group.
                let top = row.origin.y - self.metrics().palette_group_height;
                if top < bottom && row.origin.y + row.size.y > rows.origin.y {
                    self.paint_row(cx, row, index);
                }
            }
            cx.backend.restore();
        }

        if !self.finding() {
            return;
        }
        let footer = Rect {
            origin: Point2D::new(panel.origin.x, rows.origin.y + rows.size.y),
            size: Point2D::new(panel.size.x, FOOTER_HEIGHT),
        };
        divider(cx, footer.origin.y);
        // The count is the answer; the key hint takes what is left.
        let mut taken = 0.0;
        let summary = self.palette.summary.as_str();
        if !summary.is_empty() {
            let budget = footer.size.x - 2.0 * PAD;
            let summary = text_metrics::fit_chrome(cx.backend, summary, budget, SMALL_FONT);
            taken = text_metrics::measure_chrome(cx.backend, &summary, SMALL_FONT) + 16.0;
            let at = Point2D::new(
                footer.origin.x + PAD,
                centered_text_baseline_y(footer, SMALL_FONT),
            );
            paint_text(cx, &summary, at, SMALL_FONT, 400, theme.muted_foreground);
        }
        let hint = translate(self.ui, "palette.findHint");
        let budget = (footer.size.x - 2.0 * PAD - taken).max(0.0);
        let hint = text_metrics::fit_chrome(cx.backend, hint, budget, SMALL_FONT);
        let hint_width = text_metrics::measure_chrome(cx.backend, &hint, SMALL_FONT);
        let hint_x = footer.origin.x + footer.size.x - PAD - hint_width;
        paint_text(
            cx,
            &hint,
            Point2D::new(hint_x, centered_text_baseline_y(footer, SMALL_FONT)),
            SMALL_FONT,
            400,
            theme.muted_foreground,
        );
    }
}

impl Widget for CommandPalettePanel<'_> {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn layout(&self, _cx: &LayoutCx) -> LayoutBox {
        LayoutBox {
            rect: Rect {
                origin: Point2D::new(0.0, 0.0),
                size: Point2D::new(self.metrics().palette_width, self.height()),
            },
        }
    }

    fn access_node(&self) -> accesskit::Node {
        let mut node = accesskit::Node::new(accesskit::Role::Dialog);
        node.set_label(translate(
            self.ui,
            if self.finding() {
                "palette.cmd.findLayers"
            } else {
                "menu.commandPalette"
            },
        ));
        node
    }

    fn paint(&self, cx: &mut PaintCx<'_>, panel: Rect) {
        self.paint_at(cx, panel, 0);
    }
}
