//! `FilePill` — the floating file identity at the canvas top-left (#30, #402).
//!
//! `[D name • ⌄ │ page ⌄]`: the logo returns to Home, the name opens the
//! file menu (which also carries the app-level actions the retired title bar
//! used to hold), the dot shows while something is unsaved and saves it, and
//! the page's name opens the list of pages.
//!
//! The name and page slots are as wide as their labels measured in the face
//! they are painted in (#440): layout takes [`LabelWidths`], measuring while
//! painting and reading the kept widths while hit-testing, so the painted
//! pill and its click targets are one set of rects. A name longer than its
//! slot may grow is cut with an ellipsis.

use crate::theme::Theme;
use crate::widgets::chrome_hit::ChromeHit;
use crate::widgets::design_editor_mark::paint_design_editor_mark;
use crate::widgets::editor_state_ext::{theme_for, translate};
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::text_metrics::{measure_chrome_weighted, CHROME_FONT_FAMILY};
use crate::widgets::{LayoutBox, LayoutCx, PaintCx, Widget, WidgetId};
use crate::{Color, Point2D, Rect, TextLayout};
use de_editor_core::chrome_metrics::{ChromeMetrics, CHROME_PILL_HEIGHT};
use de_editor_core::editor_ui_state::EditorUiState;
use de_editor_core::{ChromeButton, EditorState};

const RADIUS: f32 = 12.0;
const LOGO: f32 = 20.0;
/// From the pill's edge to the logo, and past the last chevron.
const PAD_LEFT: f32 = 7.0;
const PAD_RIGHT: f32 = 10.0;
/// Between two marks in the pill.
const GAP: f32 = 8.0;
/// How far a click target and its wash reach past what is drawn.
const BLEED: f32 = 4.0;
/// Inset of the wash from the pill's top and bottom edge.
const WASH_INSET: f32 = 4.0;
const CHEVRON: f32 = 12.0;
const DIVIDER_H: f32 = 14.0;
/// The unsaved mark.
const DOT: f32 = 6.0;
/// Longest the names may grow before they are cut.
const NAME_MAX_W: f32 = 220.0;
const PAGE_MAX_W: f32 = 140.0;
/// Label weights, measured and painted alike.
const NAME_WEIGHT: u16 = 700;
const PAGE_WEIGHT: u16 = 600;
/// Float slack when a label is fitted back into the slot its width sized.
const FIT_EPS: f32 = 0.01;

/// Whether the document on disk matches the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveState {
    /// Bound to a file and unchanged since the last save.
    Saved,
    /// Bound to a file with edits not yet written.
    Edited,
    /// Never saved — no file to be in sync with.
    NotSaved,
}

impl SaveState {
    pub fn for_editor_ui(ui: &EditorUiState) -> Self {
        match (&ui.file_name_display, ui.document_dirty) {
            (None, _) => Self::NotSaved,
            (Some(_), true) => Self::Edited,
            (Some(_), false) => Self::Saved,
        }
    }
}

/// The pill's rects, from one layout pass shared by paint and hit-test.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilePillLayout {
    pub rect: Rect,
    /// `None` inside a VS Code embed, where the workbench owns Home.
    pub home: Option<Rect>,
    /// The name and its chevron.
    pub name: Rect,
    /// The unsaved dot, inside `name` and in front of it. `None` while
    /// there is nothing to save, and inside a VS Code embed.
    pub save: Option<Rect>,
    /// The page's name and its chevron; dropped first on a narrow canvas.
    pub page: Option<Rect>,
}

pub struct FilePill {
    pub file_name: String,
    pub page_name: String,
    pub save_state: SaveState,
    pub theme: Theme,
    pub hover: Option<ChromeButton>,
    pub pressed: Option<ChromeButton>,
    /// The VS Code embed drops Home and the save state — the workbench
    /// already owns both.
    pub embedded: bool,
    /// Preview and Present play the page they were started on: its name
    /// stays, without the list.
    pub page_locked: bool,
    metrics: &'static ChromeMetrics,
}

impl FilePill {
    pub fn for_editor(state: &EditorState) -> Self {
        let ui = &state.editor_ui;
        Self {
            file_name: ui
                .file_name_display
                .clone()
                .unwrap_or_else(|| translate(ui, "common.untitled").to_string()),
            page_name: crate::widgets::page_menu::active_page_name(state).to_string(),
            save_state: SaveState::for_editor_ui(ui),
            theme: theme_for(ui),
            hover: ui.chrome_button_hover,
            pressed: match ui.pressed_button {
                Some(de_editor_core::ButtonPressTarget::Chrome(button)) => Some(button),
                _ => None,
            },
            embedded: ui.embed == de_editor_core::EmbedHost::VsCode,
            page_locked: ui.preview.mode,
            metrics: ui.chrome_density.metrics(),
        }
    }

    /// Lay the pill out with its top-left at `origin`; `page` keeps the
    /// page's name in it.
    pub fn layout_at(
        &self,
        origin: Point2D,
        page: bool,
        widths: &mut LabelWidths<'_>,
    ) -> FilePillLayout {
        let m = self.metrics;
        let target =
            |x: f32, w: f32| Rect::xywh(x - BLEED, origin.y, w + BLEED * 2.0, CHROME_PILL_HEIGHT);
        let mut x = origin.x + PAD_LEFT;
        let home = (!self.embedded).then(|| {
            let home = target(x, LOGO);
            x += LOGO + GAP;
            home
        });
        if self.embedded {
            x = origin.x + PAD_RIGHT;
        }
        let name_x = x;
        x += widths
            .chrome_weighted(&self.file_name, m.pill_title_size, NAME_WEIGHT)
            .min(NAME_MAX_W)
            + GAP;
        let save = (!self.embedded && self.save_state != SaveState::Saved).then(|| {
            let save = target(x, DOT);
            x += DOT + GAP;
            save
        });
        x += CHEVRON;
        let name = target(name_x, x - name_x);
        let page = page.then(|| {
            // Gap, hairline, gap.
            let page_x = x + GAP * 2.0 + 1.0;
            x = page_x
                + widths
                    .chrome_weighted(&self.page_name, m.pill_label_size, PAGE_WEIGHT)
                    .min(PAGE_MAX_W)
                + self.page_chevron();
            target(page_x, x - page_x)
        });
        FilePillLayout {
            rect: Rect::xywh(
                origin.x,
                origin.y,
                x + PAD_RIGHT - origin.x,
                CHROME_PILL_HEIGHT,
            ),
            home,
            name,
            save,
            page,
        }
    }

    /// Room the page's name leaves for the list's chevron.
    fn page_chevron(&self) -> f32 {
        if self.page_locked {
            0.0
        } else {
            GAP + CHEVRON
        }
    }

    pub fn hit_test(&self, layout: &FilePillLayout, point: Point2D) -> Option<ChromeHit> {
        if !layout.rect.contains(point) {
            return None;
        }
        // The dot sits inside the name's target, so it is asked first.
        [
            (layout.home, ChromeHit::Home),
            (layout.save, ChromeHit::Save),
            (Some(layout.name), ChromeHit::ToggleFileMenu),
            (
                layout.page.filter(|_| !self.page_locked),
                ChromeHit::TogglePageMenu,
            ),
        ]
        .into_iter()
        .find_map(|(rect, hit)| rect?.contains(point).then_some(hit))
    }

    /// The rect a chrome button's tooltip / dropdown anchors to.
    pub fn button_rect(&self, layout: &FilePillLayout, button: ChromeButton) -> Option<Rect> {
        match button {
            ChromeButton::Home => layout.home,
            ChromeButton::ToggleFileMenu => Some(layout.name),
            ChromeButton::Save => layout.save,
            ChromeButton::TogglePageMenu => layout.page,
            _ => None,
        }
    }

    fn wash(&self, cx: &mut PaintCx<'_>, rect: Rect, button: ChromeButton) {
        if self.hover == Some(button) || self.pressed == Some(button) {
            let inset = Rect::xywh(
                rect.origin.x,
                rect.origin.y + WASH_INSET,
                rect.size.x,
                rect.size.y - WASH_INSET * 2.0,
            );
            cx.backend
                .fill_round_rect(inset, 7.0, self.theme.button_hover);
        }
    }

    /// A name, with the chevron that closes `target` when it opens a list.
    #[allow(clippy::too_many_arguments)]
    fn paint_menu_label(
        &self,
        cx: &mut PaintCx<'_>,
        target: Rect,
        text: &str,
        width: f32,
        size: f32,
        weight: u16,
        color: Color,
        chevron: bool,
    ) {
        let label = crate::util::ellipsize_to_width(text, width + FIT_EPS, |s| {
            measure_chrome_weighted(cx.backend, s, size, weight)
        });
        let baseline = jian_widgets::centered_text_baseline_y(target, size);
        if !label.is_empty() {
            let run = TextLayout::single_run(
                &label,
                CHROME_FONT_FAMILY,
                size,
                color.to_jian(),
                Point2D::ZERO,
            )
            .with_font_weight(weight);
            cx.backend
                .draw_text(&run, Point2D::new(target.origin.x + BLEED, baseline));
        }
        if !chevron {
            return;
        }
        draw_icon(
            cx.backend,
            Icon::ChevronDown,
            Point2D::new(
                target.origin.x + target.size.x - BLEED - CHEVRON,
                target.origin.y + (target.size.y - CHEVRON) / 2.0,
            ),
            CHEVRON,
            self.theme.muted_subtle,
            1.5,
        );
    }

    pub fn paint_layout(&self, cx: &mut PaintCx<'_>, layout: &FilePillLayout) {
        let theme = self.theme;
        let m = self.metrics;
        cx.backend.fill_round_rect(layout.rect, RADIUS, theme.card);
        cx.backend
            .stroke_round_rect(layout.rect, RADIUS, theme.border, 1.0);
        let center_y = layout.rect.origin.y + CHROME_PILL_HEIGHT / 2.0;

        if let Some(home) = layout.home {
            self.wash(cx, home, ChromeButton::Home);
            paint_design_editor_mark(
                cx.backend,
                Point2D::new(home.origin.x + BLEED, center_y - LOGO / 2.0),
                LOGO,
            );
        }

        self.wash(cx, layout.name, ChromeButton::ToggleFileMenu);
        let dot_w = layout.save.map_or(0.0, |_| DOT + GAP);
        self.paint_menu_label(
            cx,
            layout.name,
            &self.file_name,
            layout.name.size.x - BLEED * 2.0 - CHEVRON - GAP - dot_w,
            m.pill_title_size,
            NAME_WEIGHT,
            theme.foreground,
            true,
        );
        if let Some(save) = layout.save {
            self.wash(cx, save, ChromeButton::Save);
            cx.backend.fill_oval(
                Rect::xywh(save.origin.x + BLEED, center_y - DOT / 2.0, DOT, DOT),
                theme.status_warning,
            );
        }

        if let Some(page) = layout.page {
            let divider_x = page.origin.x + BLEED - GAP - 1.0;
            cx.backend.fill_rect(
                Rect::xywh(divider_x, center_y - DIVIDER_H / 2.0, 1.0, DIVIDER_H),
                theme.border,
            );
            self.wash(cx, page, ChromeButton::TogglePageMenu);
            self.paint_menu_label(
                cx,
                page,
                &self.page_name,
                page.size.x - BLEED * 2.0 - self.page_chevron(),
                m.pill_label_size,
                PAGE_WEIGHT,
                theme.muted_foreground,
                !self.page_locked,
            );
        }
    }
}

impl Widget for FilePill {
    fn id(&self) -> WidgetId {
        WidgetId::new(5000)
    }

    fn layout(&self, _cx: &LayoutCx) -> LayoutBox {
        LayoutBox {
            rect: Rect {
                origin: Point2D::ZERO,
                size: self
                    .layout_at(Point2D::ZERO, true, &mut LabelWidths::cached())
                    .rect
                    .size,
            },
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        let layout = self.layout_at(
            rect.origin,
            true,
            &mut LabelWidths::measuring(&mut *cx.backend),
        );
        self.paint_layout(cx, &layout);
    }

    fn access_node(&self) -> accesskit::Node {
        let mut node = accesskit::Node::new(accesskit::Role::Toolbar);
        node.set_label("File");
        node
    }
}
