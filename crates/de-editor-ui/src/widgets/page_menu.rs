//! The file pill's page list (#402): every page of the document, the one on
//! show checked. Picking a row switches to it, as its row in the Layers tab
//! does. The list is the shared `Select` popup, hung under the pill.

use crate::theme::Theme;
use crate::widgets::editor_state_ext::theme_for;
use crate::widgets::host_canvas_geometry::chrome_layout;
use crate::widgets::host_overlay_geometry::file_pill_anchor;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};
use de_editor_core::{host_press_transitions as core_press, EditorState};
pub use jian_widgets::components::select::SelectHit;
use jian_widgets::components::select::{Select, SelectItem, SelectState, MAX_VISIBLE_ROWS};

pub const PAGE_MENU_WIDTH: f32 = 220.0;
const ROW_HEIGHT: f32 = 30.0;
/// What a document without a page list calls its one page, as the Layers
/// tab does.
const SINGLE_PAGE: &str = "Page 1";

/// The name of the page on show.
pub fn active_page_name(state: &EditorState) -> &str {
    page_names(state)
        .nth(state.ui.active_page_index)
        .unwrap_or(SINGLE_PAGE)
}

fn page_names(state: &EditorState) -> impl Iterator<Item = &str> {
    let pages = state.doc.pages.as_deref().unwrap_or_default();
    pages
        .iter()
        .map(|page| page.name.as_str())
        .chain(pages.is_empty().then_some(SINGLE_PAGE))
}

pub struct PageMenu<'a> {
    pub theme: Theme,
    pub state: &'a SelectState,
    items: Vec<SelectItem<'a>>,
}

impl<'a> PageMenu<'a> {
    pub fn for_editor(state: &'a EditorState) -> Self {
        let active = state.ui.active_page_index;
        Self {
            theme: theme_for(&state.editor_ui),
            state: &state.editor_ui.page_menu,
            items: page_names(state)
                .enumerate()
                .map(|(i, label)| SelectItem {
                    label,
                    selected: i == active,
                    disabled: false,
                })
                .collect(),
        }
    }

    /// The popup under the page's name, inside the window.
    pub fn rect(&self, state: &EditorState, viewport_w: f32, viewport_h: f32) -> Rect {
        let pill = file_pill_anchor(state, viewport_w, viewport_h);
        let anchor = chrome_layout(state, viewport_w, viewport_h)
            .file_pill
            .and_then(|layout| layout.page)
            .unwrap_or(pill);
        let x = anchor
            .origin
            .x
            .min(viewport_w - PAGE_MENU_WIDTH - 8.0)
            .max(8.0);
        let rows = self.items.len().min(MAX_VISIBLE_ROWS) as f32;
        Rect::xywh(
            x,
            pill.origin.y + pill.size.y + 6.0,
            PAGE_MENU_WIDTH,
            rows * ROW_HEIGHT,
        )
    }

    pub fn max_scroll(&self) -> f32 {
        self.items.len().saturating_sub(MAX_VISIBLE_ROWS) as f32 * ROW_HEIGHT
    }

    pub fn hit(&self, panel: Rect, point: Point2D) -> SelectHit {
        Select::hit(
            self.state,
            popup_anchor(panel),
            panel,
            self.items.len(),
            point,
            &crate::widgets::button::tokens_from_theme(&self.theme),
        )
    }

    pub fn paint(&self, cx: &mut PaintCx<'_>, panel: Rect) {
        Select {
            state: self.state,
            items: &self.items,
        }
        .paint(
            cx.backend,
            popup_anchor(panel),
            panel,
            &crate::widgets::button::tokens_from_theme(&self.theme),
        );
    }
}

/// `Select` hangs its popup under an anchor; a flat one at the panel's top
/// puts it exactly there.
fn popup_anchor(panel: Rect) -> Rect {
    Rect::xywh(panel.origin.x, panel.origin.y, panel.size.x, 0.0)
}

/// The open list's rect; `None` while it is closed.
pub fn open_rect(state: &EditorState, viewport_w: f32, viewport_h: f32) -> Option<Rect> {
    state
        .editor_ui
        .page_menu
        .open
        .then(|| PageMenu::for_editor(state).rect(state, viewport_w, viewport_h))
}

/// Scroll the list that just opened so the page on show is in the middle.
pub fn reveal_active(state: &mut EditorState) {
    let above = state
        .ui
        .active_page_index
        .saturating_sub(MAX_VISIBLE_ROWS / 2);
    let max = PageMenu::for_editor(state).max_scroll();
    state.editor_ui.page_menu.scroll.offset = (above as f32 * ROW_HEIGHT).min(max);
}

/// What a press on the open list did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageMenuPress {
    /// Another page is on show: the host fits its content.
    Switched,
    /// The press ends here.
    Consumed,
    /// Off the list, which is closed now; the press goes on.
    Outside,
}

/// Route a press; `None` while the list is closed.
pub fn press(
    state: &mut EditorState,
    viewport_w: f32,
    viewport_h: f32,
    point: Point2D,
) -> Option<PageMenuPress> {
    let panel = open_rect(state, viewport_w, viewport_h)?;
    Some(match PageMenu::for_editor(state).hit(panel, point) {
        SelectHit::Row(index) => {
            core_press::close_page_menu(&mut state.editor_ui);
            if index == state.ui.active_page_index || !state.set_active_page(index) {
                PageMenuPress::Consumed
            } else {
                PageMenuPress::Switched
            }
        }
        SelectHit::Inside => PageMenuPress::Consumed,
        SelectHit::Outside => {
            core_press::close_page_menu(&mut state.editor_ui);
            PageMenuPress::Outside
        }
    })
}

/// Track the row under the pointer. `None` while the list is closed, else
/// whether the row changed.
pub fn hover(
    state: &mut EditorState,
    viewport_w: f32,
    viewport_h: f32,
    point: Point2D,
) -> Option<bool> {
    let panel = open_rect(state, viewport_w, viewport_h)?;
    let row = match PageMenu::for_editor(state).hit(panel, point) {
        SelectHit::Row(index) => Some(index),
        SelectHit::Inside | SelectHit::Outside => None,
    };
    let changed = state.editor_ui.page_menu.hover != row;
    state.editor_ui.page_menu.hover = row;
    Some(changed)
}

/// Wheel over the list: `None` when the pointer is not on it, else whether
/// it moved.
pub fn scroll(
    state: &mut EditorState,
    viewport_w: f32,
    viewport_h: f32,
    point: Point2D,
    delta_y: f32,
) -> Option<bool> {
    open_rect(state, viewport_w, viewport_h)?
        .contains(point)
        .then_some(())?;
    let max = PageMenu::for_editor(state).max_scroll();
    let offset = &mut state.editor_ui.page_menu.scroll.offset;
    let next = (*offset - delta_y).clamp(0.0, max);
    let moved = next != *offset;
    *offset = next;
    Some(moved)
}
