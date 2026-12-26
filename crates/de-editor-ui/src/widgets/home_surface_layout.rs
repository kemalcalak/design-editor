//! Geometry for the Home surface: one rect set that paint and hit-test
//! both read, already scroll-translated. Split from the `home_surface`
//! spine so each stays under the repo's 800-line ceiling.
//!
//! Labelled controls are as wide as their labels measured in the face and
//! weight paint draws them in (#440): layout takes [`LabelWidths`], which
//! paint runs measuring and hit-test runs cached.

use super::copy::{kind_label, size_chip_label, tr};
use super::SANS;
use crate::widgets::label_widths::LabelWidths;
use crate::Rect;
use de_editor_core::chrome_metrics::{ChromeDensity, ChromeMetrics};
use de_editor_core::{HomeFamily, HomeSize, Locale, RecentView};

/// Windows narrower than this collapse the sidebar to an icon rail.
pub const RAIL_BREAK_W: f32 = 900.0;
pub const RAIL_W: f32 = 64.0;
/// Home's own top bar; the column scrolls under it.
pub const HOME_TOPBAR_H: f32 = 60.0;
pub use crate::widgets::window_strip::WINDOW_STRIP_H;

/// Width of the pager's "2 / 5" label.
const PAGE_LABEL_W: f32 = 56.0;
/// The prompt column, and the room kept beside it.
const COLUMN_W: f32 = 720.0;
const GUTTER: f32 = 40.0;
const GUTTER_NARROW: f32 = 20.0;
/// From the top bar to the heading.
const PAD_TOP: f32 = 44.0;
const PAD_TOP_NARROW: f32 = 20.0;
const PAD_BOTTOM: f32 = 40.0;
/// The sidebar's own inset, and the one inside its rows.
const SIDE_PAD: f32 = 10.0;
pub(crate) const NAV_PAD: f32 = 10.0;
/// Between the prompt column's blocks.
const BLOCK_GAP: f32 = 14.0;
pub(crate) const HEADING_FONT: f32 = 26.0;
pub(crate) const HEADING_WEIGHT: u16 = 800;
const HEADING_H: f32 = 34.0;
const CHIP_GAP: f32 = 6.0;
const CHIP_PAD: f32 = 10.0;
/// Room for the three lines the prompt shows before it scrolls.
const INPUT_H: f32 = 77.0;
/// The buttons under the prompt, and the padding around them.
const TOOL_H: f32 = 30.0;
const COMPOSER_PAD: f32 = 11.0;
const COMPOSER_TEXT_X: f32 = 19.0;
const SEND_SIZE: f32 = 28.0;
const SIZE_CHIP_MIN_W: f32 = 138.0;
pub(crate) const SIZE_CHIP_FONT: f32 = 12.0;
pub(crate) const SIZE_CHIP_WEIGHT: u16 = 600;
pub(crate) const MODEL_FONT: f32 = 12.0;
pub(crate) const MODEL_WEIGHT: u16 = 500;
const SIZE_MENU_W: f32 = 220.0;
pub(crate) const SIZE_MENU_HEADER_H: f32 = 26.0;
pub(crate) const SIZE_ROW_H: f32 = 32.0;
/// An import link: its icon, the gap to its label, and the padding that is
/// half the space between two of them.
const IMPORT_H: f32 = 28.0;
pub(crate) const IMPORT_ICON: f32 = 14.0;
pub(crate) const IMPORT_PAD: f32 = 5.0;
pub(crate) const IMPORT_ICON_GAP: f32 = 6.0;
const IMPORT_GAP: f32 = 10.0;
pub(crate) const IMPORT_FONT: f32 = 12.5;
pub(crate) const IMPORT_WEIGHT: u16 = 600;
/// The import links' labels, in order (paint and layout share them).
pub(crate) const IMPORT_KEYS: [&str; 4] = [
    "home.import.figma",
    "home.import.penDev",
    "home.import.web",
    "home.import.screenshot",
];
/// A kind chip and the top bar's buttons are semibold.
pub(crate) const BUTTON_WEIGHT: u16 = 600;
const MODEL_ADD_WEIGHT: u16 = 500;
const LOCALE_CODE_WEIGHT: u16 = 600;
const LOCALE_CODE_FONT: f32 = 12.0;
/// From the imports to the Recent files.
const RECENT_LEAD: f32 = 66.0;
const RECENT_HEADER_H: f32 = 28.0;
/// The grid / list segments.
const VIEW_W: f32 = 78.0;
const VIEW_CELL_W: f32 = 36.0;
const VIEW_CELL_H: f32 = 24.0;
const PAGER_SIZE: f32 = 28.0;
const CARD_GAP: f32 = 20.0;
const CARD_ROW_GAP: f32 = 24.0;
pub(crate) const CARD_THUMB_H: f32 = 150.0;
const CARD_H: f32 = CARD_THUMB_H + 44.0;
pub(crate) const LIST_HEADER_H: f32 = 34.0;
pub(crate) const LIST_ROW_H: f32 = 56.0;
const EMPTY_H: f32 = 206.0;

/// The type size of the kind chips and the top bar's buttons.
pub(crate) fn button_font(m: &ChromeMetrics) -> f32 {
    m.home_text_size - 1.0
}

/// What layout needs to know about the live state.
#[derive(Debug, Clone, Copy)]
pub struct HomeLayoutInput<'a> {
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub scroll_y: f32,
    pub locale: Locale,
    pub density: ChromeDensity,
    pub task: HomeFamily,
    pub size: HomeSize,
    /// The model button's label; ignored when `usable_agent` is false
    /// (the "Add a model provider →" link takes the slot).
    pub model_label: &'a str,
    pub usable_agent: bool,
    /// Files on the Recent page shown.
    pub recent_count: usize,
    /// Pages the visible recent files fill; the pager shows past one.
    pub recent_pages: usize,
    pub recent_view: RecentView,
}

/// Every rect the surface paints, in viewport coordinates. Zero-sized
/// rects mark absent targets.
#[derive(Debug, Clone, PartialEq)]
pub struct HomeLayout {
    /// The sidebar is a 64 px icon rail (narrow window).
    pub rail: bool,
    pub sidebar: Rect,
    pub top_bar: Rect,
    pub brand_mark: Rect,
    /// Recents, Templates, Design systems, Settings.
    pub nav: [Rect; 4],
    /// The MCP status line at the sidebar's foot; opens the connect popover.
    pub mcp_card: Rect,
    /// The language button left of Open file (globe + code + chevron).
    pub locale_button: Rect,
    pub open_file: Rect,
    pub new_file: Rect,
    /// The scrolled content's visible region (below the top bar).
    pub viewport_body: Rect,
    pub column: Rect,
    /// "What are you designing?"
    pub heading: Rect,
    pub chips: [Rect; 6],
    pub composer: Rect,
    pub input_box: Rect,
    pub toolbar: Rect,
    pub attach: Rect,
    pub size_chip: Rect,
    /// The model button, or the "Add a model provider →" link.
    pub model_chip: Rect,
    pub send: Rect,
    pub size_menu: Rect,
    pub size_rows: [Rect; 3],
    pub imports: [Rect; 4],
    /// The Recent files' title row, as wide as the main area.
    pub recent_header: Rect,
    pub view_grid: Rect,
    pub view_list: Rect,
    /// The Recent pager (previous, "2 / 5", next); zero with one page.
    pub page_prev: Rect,
    pub page_label: Rect,
    pub page_next: Rect,
    /// The list's frame, or the empty-state panel.
    pub recent_frame: Rect,
    /// One rect per listed file: grid cards or list rows.
    pub recent_items: Vec<Rect>,
    /// The page's full height at scroll 0, for the scroll clamp.
    pub content_h: f32,
}

/// The width of a kind chip (label + padding).
pub(crate) fn chip_width(
    labels: &mut LabelWidths<'_>,
    locale: Locale,
    family: HomeFamily,
    m: &ChromeMetrics,
) -> f32 {
    let label = kind_label(locale, family);
    labels.styled(label, button_font(m), SANS, BUTTON_WEIGHT) + 2.0 * CHIP_PAD
}

/// The page-size dropdown: its label, then a chevron.
pub(crate) fn size_chip_width(labels: &mut LabelWidths<'_>, locale: Locale, size: HomeSize) -> f32 {
    let label = size_chip_label(locale, size);
    let label = labels.styled(&label, SIZE_CHIP_FONT, SANS, SIZE_CHIP_WEIGHT);
    (10.0 + label + 8.0 + 12.0 + 8.0).max(SIZE_CHIP_MIN_W)
}

/// The model slot's width: label + chevron, or the provider link + arrow.
pub(crate) fn model_slot_width(
    labels: &mut LabelWidths<'_>,
    locale: Locale,
    label: &str,
    usable: bool,
) -> f32 {
    if usable {
        (labels.styled(label, MODEL_FONT, SANS, MODEL_WEIGHT) + 8.0 + 12.0 + 8.0).min(260.0)
    } else {
        let add = tr(locale, "home.model.addProvider");
        labels.styled(add, MODEL_FONT, SANS, MODEL_ADD_WEIGHT) + 6.0 + 12.0 + 8.0
    }
}

/// The language button's label: the locale's short code ("TR", "EN").
pub(crate) fn locale_code(locale: Locale) -> String {
    locale.code().split('-').next().unwrap_or("").to_uppercase()
}

fn locale_button_width(labels: &mut LabelWidths<'_>, locale: Locale) -> f32 {
    let code = labels.styled(
        &locale_code(locale),
        LOCALE_CODE_FONT,
        SANS,
        LOCALE_CODE_WEIGHT,
    );
    10.0 + 16.0 + 6.0 + code + 4.0 + 12.0 + 8.0
}

/// A top-bar button: icon, then the label.
fn button_width(
    labels: &mut LabelWidths<'_>,
    locale: Locale,
    key: &'static str,
    m: &ChromeMetrics,
) -> f32 {
    let label = labels.styled(tr(locale, key), button_font(m), SANS, BUTTON_WEIGHT);
    10.0 + 14.0 + 6.0 + label + 10.0
}

fn import_width(labels: &mut LabelWidths<'_>, locale: Locale, key: &'static str) -> f32 {
    let label = labels.styled(tr(locale, key), IMPORT_FONT, SANS, IMPORT_WEIGHT);
    2.0 * IMPORT_PAD + IMPORT_ICON + IMPORT_ICON_GAP + label
}

/// `widths` side by side from `x`, wrapping at `max_w`; returns the boxes
/// and the bottom of the last row.
fn flow_row<const N: usize>(
    widths: [f32; N],
    x: f32,
    y: f32,
    max_w: f32,
    h: f32,
    gap: f32,
) -> ([Rect; N], f32) {
    let (mut at, mut top) = (x, y);
    let boxes = widths.map(|w| {
        if at > x && at + w > x + max_w {
            at = x;
            top += h + gap;
        }
        let rect = Rect::xywh(at, top, w.min(max_w), h);
        at += w + gap;
        rect
    });
    (boxes, top + h)
}

/// Resolve the full rect set (see `HomeLayout`).
pub fn home_layout(input: HomeLayoutInput<'_>, labels: &mut LabelWidths<'_>) -> HomeLayout {
    let w = input.viewport_w.max(1.0);
    let h = input.viewport_h.max(1.0);
    let rail = w < RAIL_BREAK_W;
    let m = input.density.metrics();
    let side_w = if rail { RAIL_W } else { m.home_sidebar_width };
    let sidebar = Rect::xywh(0.0, 0.0, side_w, h);

    // Sidebar. The window-control cluster owns the title strip's left
    // edge on every platform, so the brand sits on its own row below it.
    let nav_h = m.home_nav_row_height;
    let brand_x = if rail {
        (side_w - 22.0) / 2.0
    } else {
        SIDE_PAD + NAV_PAD
    };
    let brand_mark = Rect::xywh(brand_x, WINDOW_STRIP_H + 4.0, 22.0, 22.0);
    let nav_top = brand_mark.origin.y + brand_mark.size.y + 20.0;
    let nav_at = |y: f32| Rect::xywh(SIDE_PAD, y, side_w - 2.0 * SIDE_PAD, nav_h);
    let nav = [0.0, 1.0, 2.0, 3.0].map(|i| nav_at(nav_top + i * (nav_h + m.home_nav_row_gap)));
    let mcp_card = nav_at(h - 12.0 - nav_h);

    // Top bar.
    let main_x = side_w;
    let main_w = (w - side_w).max(1.0);
    let top_bar = Rect::xywh(main_x, 0.0, main_w, HOME_TOPBAR_H);
    let button_h = m.home_button_height;
    let button_y = 31.0 - button_h / 2.0;
    let new_w = button_width(labels, input.locale, "home.top.newFile", m);
    let open_w = button_width(labels, input.locale, "home.top.openFile", m);
    let new_file = Rect::xywh(w - 20.0 - new_w, button_y, new_w, button_h);
    let open_file = Rect::xywh(new_file.origin.x - 6.0 - open_w, button_y, open_w, button_h);
    let locale_w = locale_button_width(labels, input.locale);
    let locale_button = Rect::xywh(
        open_file.origin.x - 6.0 - locale_w,
        button_y,
        locale_w,
        button_h,
    );

    // The prompt column, centred in the main area.
    let gutter = if rail { GUTTER_NARROW } else { GUTTER };
    let wide_x = main_x + gutter;
    let wide_w = (main_w - 2.0 * gutter).max(1.0);
    let col_w = COLUMN_W.min(wide_w);
    let col_x = main_x + (main_w - col_w) / 2.0;
    let scroll = input.scroll_y.max(0.0);
    let top = HOME_TOPBAR_H + if rail { PAD_TOP_NARROW } else { PAD_TOP };
    let mut y = top - scroll;
    let body_start = y;
    let heading = Rect::xywh(col_x, y, col_w, HEADING_H);
    y += HEADING_H + BLOCK_GAP;

    let widths = HomeFamily::ALL.map(|family| chip_width(labels, input.locale, family, m));
    let (chips, bottom) = flow_row(widths, col_x, y, col_w, button_h - 2.0, CHIP_GAP);
    y = bottom + BLOCK_GAP;

    // Composer.
    let composer_h = INPUT_H + TOOL_H + COMPOSER_PAD;
    let composer = Rect::xywh(col_x, y, col_w, composer_h);
    let input_box = Rect::xywh(col_x, y, col_w, INPUT_H);
    let toolbar = Rect::xywh(col_x, y + INPUT_H, col_w, TOOL_H);
    let ty = toolbar.origin.y;
    let attach = Rect::xywh(col_x + COMPOSER_TEXT_X, ty, TOOL_H, TOOL_H);
    let size_chip = Rect::xywh(
        attach.origin.x + TOOL_H + 4.0,
        ty,
        size_chip_width(labels, input.locale, input.size),
        TOOL_H,
    );
    let send = Rect::xywh(
        col_x + col_w - COMPOSER_PAD - SEND_SIZE,
        ty + (TOOL_H - SEND_SIZE) / 2.0,
        SEND_SIZE,
        SEND_SIZE,
    );
    // A long model name gives way to the size beside it.
    let model_room = (send.origin.x - 8.0 - size_chip.origin.x - size_chip.size.x).max(0.0);
    let model_w = model_slot_width(labels, input.locale, input.model_label, input.usable_agent)
        .min(model_room);
    let model_chip = Rect::xywh(
        send.origin.x - 4.0 - model_w,
        ty + 2.0,
        model_w,
        TOOL_H - 4.0,
    );

    let option_count = input.task.sizes().len();
    let size_menu = Rect::xywh(
        size_chip.origin.x,
        size_chip.origin.y + size_chip.size.y + 6.0,
        SIZE_MENU_W,
        12.0 + SIZE_MENU_HEADER_H + option_count as f32 * (SIZE_ROW_H + 2.0),
    );
    let mut size_rows = [Rect::ZERO; 3];
    for (row, slot) in size_rows.iter_mut().enumerate().take(option_count) {
        *slot = Rect::xywh(
            size_menu.origin.x + 6.0,
            size_menu.origin.y + 6.0 + SIZE_MENU_HEADER_H + row as f32 * (SIZE_ROW_H + 2.0),
            SIZE_MENU_W - 12.0,
            SIZE_ROW_H,
        );
    }
    y = composer.origin.y + composer.size.y + BLOCK_GAP;

    let widths = IMPORT_KEYS.map(|key| import_width(labels, input.locale, key));
    let (imports, bottom) = flow_row(widths, col_x, y, col_w, IMPORT_H, IMPORT_GAP);
    y = bottom + RECENT_LEAD;

    // Recent, over the whole main area.
    let recent_header = Rect::xywh(wide_x, y, wide_w, RECENT_HEADER_H);
    let has_files = input.recent_count > 0;
    let toggle_x = wide_x + wide_w - VIEW_W;
    let (view_grid, view_list) = if has_files {
        let cell = |x: f32| Rect::xywh(x, y + 2.0, VIEW_CELL_W, VIEW_CELL_H);
        (cell(toggle_x + 2.0), cell(toggle_x + 40.0))
    } else {
        (Rect::ZERO, Rect::ZERO)
    };
    let (page_prev, page_label, page_next) = if has_files && input.recent_pages > 1 {
        let next = Rect::xywh(toggle_x - 6.0 - PAGER_SIZE, y, PAGER_SIZE, PAGER_SIZE);
        let label = Rect::xywh(next.origin.x - PAGE_LABEL_W, y, PAGE_LABEL_W, PAGER_SIZE);
        let prev = Rect::xywh(label.origin.x - PAGER_SIZE, y, PAGER_SIZE, PAGER_SIZE);
        (prev, label, next)
    } else {
        (Rect::ZERO, Rect::ZERO, Rect::ZERO)
    };
    y += RECENT_HEADER_H + BLOCK_GAP;
    let count = input.recent_count.min(de_editor_core::HOME_RECENT_MAX);
    let mut recent_items = Vec::with_capacity(count);
    let recent_frame;
    if !has_files {
        recent_frame = Rect::xywh(wide_x, y, wide_w, EMPTY_H);
        y += EMPTY_H;
    } else if input.recent_view == RecentView::List {
        let frame_h = LIST_HEADER_H + count as f32 * (LIST_ROW_H + 1.0);
        recent_frame = Rect::xywh(wide_x, y, wide_w, frame_h);
        for row in 0..count {
            recent_items.push(Rect::xywh(
                wide_x,
                y + LIST_HEADER_H + 1.0 + row as f32 * (LIST_ROW_H + 1.0),
                wide_w,
                LIST_ROW_H,
            ));
        }
        y += frame_h;
    } else {
        recent_frame = Rect::ZERO;
        let cols = if wide_w >= 900.0 {
            4
        } else if wide_w >= 640.0 {
            3
        } else {
            2
        };
        let card_w = (wide_w - CARD_GAP * (cols - 1) as f32) / cols as f32;
        for item in 0..count {
            let (row, col) = (item / cols, item % cols);
            recent_items.push(Rect::xywh(
                wide_x + col as f32 * (card_w + CARD_GAP),
                y + row as f32 * (CARD_H + CARD_ROW_GAP),
                card_w,
                CARD_H,
            ));
        }
        let rows = count.div_ceil(cols);
        y += rows as f32 * CARD_H + rows.saturating_sub(1) as f32 * CARD_ROW_GAP;
    }
    let content_h = y - body_start + top + PAD_BOTTOM;

    HomeLayout {
        rail,
        sidebar,
        top_bar,
        brand_mark,
        nav,
        mcp_card,
        locale_button,
        open_file,
        new_file,
        viewport_body: Rect::xywh(main_x, HOME_TOPBAR_H, main_w, (h - HOME_TOPBAR_H).max(0.0)),
        column: Rect::xywh(col_x, top - scroll, col_w, content_h - top - PAD_BOTTOM),
        heading,
        chips,
        composer,
        input_box,
        toolbar,
        attach,
        size_chip,
        model_chip,
        send,
        size_menu,
        size_rows,
        imports,
        recent_header,
        view_grid,
        view_list,
        page_prev,
        page_label,
        page_next,
        recent_frame,
        recent_items,
        content_h,
    }
}

/// The largest scroll offset for this input: the page's height past the
/// visible body, never negative.
pub fn home_max_scroll(input: HomeLayoutInput<'_>, labels: &mut LabelWidths<'_>) -> f32 {
    let layout = home_layout(
        HomeLayoutInput {
            scroll_y: 0.0,
            ..input
        },
        labels,
    );
    (layout.content_h - input.viewport_h.max(1.0)).max(0.0)
}
