//! Home's Recent pager (#487): pages over the visible files, the offset
//! hit indices, the pager controls in both views, hidden missing files.

use super::*;
use crate::widgets::test_capture_backend::CaptureBackend;
use de_editor_core::{RecentFile, HOME_RECENT_MAX};

const W: f32 = 1440.0;
const H: f32 = 900.0;

fn state_with(files: usize, view: RecentView) -> EditorState {
    let mut state = EditorState::default();
    state.editor_ui.locale = Locale::EnUs;
    state.editor_ui.home.show(false);
    state.editor_ui.home.recent_view = view;
    state.editor_ui.recent_files = (0..files)
        .map(|i| RecentFile {
            path: format!("/tmp/file-{i}.de"),
            modified_at: i as u64,
        })
        .collect();
    state
}

fn center(rect: Rect) -> Point2D {
    Point2D::new(
        rect.origin.x + rect.size.x / 2.0,
        rect.origin.y + rect.size.y / 2.0,
    )
}

#[test]
fn one_page_shows_no_pager() {
    let state = state_with(HOME_RECENT_MAX, RecentView::Grid);
    let home = HomeSurface::for_editor(&state).unwrap();
    let l = home.layout(W, H);
    assert_eq!(l.page_prev.size.x, 0.0);
    assert_eq!(l.page_next.size.x, 0.0);
}

#[test]
fn a_page_lists_its_slice_and_hits_carry_the_visible_index() {
    for view in [RecentView::Grid, RecentView::List] {
        let mut state = state_with(HOME_RECENT_MAX + 3, view);
        state.editor_ui.home.recent_page = 1;
        let home = HomeSurface::for_editor(&state).unwrap();
        assert_eq!(home.recent.len(), 3);
        assert_eq!(home.recent[0].name, format!("file-{HOME_RECENT_MAX}"));
        let l = home.layout(W, H);
        assert_eq!(l.recent_items.len(), 3);
        assert_eq!(
            home.hit_test(W, H, center(l.recent_items[1])),
            Some(HomeHit::Recent(HOME_RECENT_MAX + 1))
        );
        assert_eq!(
            home.hit_test(W, H, center(l.page_prev)),
            Some(HomeHit::RecentPagePrev)
        );
        assert_eq!(
            home.hit_test(W, H, center(l.page_next)),
            Some(HomeHit::RecentPageNext)
        );
        // The pager sits in the header row, clear of the view toggle.
        assert!(l.page_next.origin.x + l.page_next.size.x <= l.view_grid.origin.x);
    }
}

#[test]
fn a_stale_page_is_pulled_back_and_missing_files_are_hidden() {
    let mut state = state_with(HOME_RECENT_MAX + 3, RecentView::Grid);
    state.editor_ui.home.recent_page = 9;
    let home = HomeSurface::for_editor(&state).unwrap();
    assert_eq!(home.recent_page, 1);
    assert_eq!(home.recent.len(), 3);

    // Every file past the first page is missing: one page, no pager.
    let missing = (HOME_RECENT_MAX..HOME_RECENT_MAX + 3).map(|i| format!("/tmp/file-{i}.de"));
    state.editor_ui.set_missing_recent(missing.collect());
    let home = HomeSurface::for_editor(&state).unwrap();
    assert_eq!(home.recent_total, HOME_RECENT_MAX);
    assert_eq!(home.recent.len(), HOME_RECENT_MAX);
    assert_eq!(home.layout(W, H).page_next.size.x, 0.0);
}

#[test]
fn the_pager_paints_its_page_label() {
    let mut state = state_with(2 * HOME_RECENT_MAX + 1, RecentView::Grid);
    state.editor_ui.home.recent_page = 1;
    let home = HomeSurface::for_editor(&state).unwrap();
    let mut backend = CaptureBackend::default();
    let mut cx = PaintCx {
        backend: &mut backend,
    };
    home.paint(&mut cx, Rect::xywh(0.0, 0.0, W, H));
    assert!(backend.texts.iter().any(|(text, _)| text == "2 / 3"));
}
