//! Geometry contract for the approved Home frame (#402, 1440 × 900) and
//! narrower windows.

use super::layout::*;
use crate::widgets::label_widths::LabelWidths;
use crate::{Point2D, Rect};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::{HomeFamily, HomeSize, Locale, RecentView};

/// Layout from the kept label widths, as hit-test runs it.
fn home_layout(input: HomeLayoutInput<'_>) -> HomeLayout {
    super::layout::home_layout(input, &mut LabelWidths::cached())
}

fn home_max_scroll(input: HomeLayoutInput<'_>) -> f32 {
    super::layout::home_max_scroll(input, &mut LabelWidths::cached())
}

fn input(w: f32, recent: usize, view: RecentView) -> HomeLayoutInput<'static> {
    HomeLayoutInput {
        viewport_w: w,
        viewport_h: 900.0,
        scroll_y: 0.0,
        locale: Locale::EnUs,
        density: ChromeDensity::Compact,
        task: HomeFamily::LandingPage,
        size: HomeSize::Desktop1440,
        model_label: "gpt-5 · Gateway",
        usable_agent: true,
        recent_count: recent.min(de_editor_core::HOME_RECENT_MAX),
        recent_pages: recent.div_ceil(de_editor_core::HOME_RECENT_MAX).max(1),
        recent_view: view,
    }
}

fn right(rect: Rect) -> f32 {
    rect.origin.x + rect.size.x
}

fn bottom(rect: Rect) -> f32 {
    rect.origin.y + rect.size.y
}

#[test]
fn wide_frame_matches_the_approved_design() {
    let l = home_layout(input(1440.0, 4, RecentView::Grid));
    assert!(!l.rail);
    assert_eq!(l.sidebar.size.x, 212.0);
    // The prompt column: 720 wide, centred in the main area.
    assert_eq!((l.column.origin.x, l.column.size.x), (466.0, 720.0));
    assert_eq!(l.heading.origin, Point2D::new(466.0, 104.0));
    assert_eq!(l.chips[0].origin, Point2D::new(466.0, 152.0));
    assert_eq!(l.composer.origin, Point2D::new(466.0, 194.0));
    assert_eq!(l.composer.size.x, 720.0);
    assert!(l.chips.iter().all(|c| c.origin.y == l.chips[0].origin.y));
    assert!(l
        .imports
        .iter()
        .all(|c| c.origin.y == l.imports[0].origin.y));
    // Recent runs over the whole main area, 40 px from its sides.
    assert_eq!(l.recent_header.origin, Point2D::new(252.0, 420.0));
    assert_eq!(right(l.recent_header), 1400.0);
    assert_eq!(l.recent_items.len(), 4);
    assert_eq!(l.recent_items[0].origin, Point2D::new(252.0, 462.0));
    assert_eq!(l.recent_items[0].size.x, 272.0);
    assert_eq!(l.recent_items[1].origin, Point2D::new(544.0, 462.0));
    assert_eq!(right(l.recent_items[3]), 1400.0);
    // Top bar buttons hug the right edge, New file last.
    assert_eq!(right(l.new_file), 1420.0);
    assert!(right(l.open_file) < l.new_file.origin.x);
    assert!(right(l.locale_button) < l.open_file.origin.x);
}

#[test]
fn sidebar_lists_its_rows_under_the_brand_and_the_status_at_the_foot() {
    for density in ChromeDensity::ALL {
        let l = home_layout(HomeLayoutInput {
            density,
            ..input(1440.0, 0, RecentView::Grid)
        });
        let m = density.metrics();
        assert_eq!(l.sidebar.size.x, m.home_sidebar_width);
        // The brand sits on its own row under the window-control strip.
        assert!(l.brand_mark.origin.y >= WINDOW_STRIP_H);
        assert!(l.nav[0].origin.y >= bottom(l.brand_mark) + 12.0);
        for pair in l.nav.windows(2) {
            assert_eq!(pair[1].origin.y - bottom(pair[0]), m.home_nav_row_gap);
            assert_eq!(pair[0].size.y, m.home_nav_row_height);
        }
        assert_eq!(bottom(l.mcp_card), 900.0 - 12.0);
        assert!(l.mcp_card.origin.y > bottom(l.nav[3]));
    }
}

#[test]
fn composer_toolbar_orders_attach_size_model_send() {
    let l = home_layout(input(1440.0, 0, RecentView::Grid));
    assert!(right(l.attach) < l.size_chip.origin.x);
    assert!(right(l.size_chip) < l.model_chip.origin.x);
    assert!(right(l.model_chip) < l.send.origin.x);
    assert_eq!(right(l.send), right(l.composer) - 11.0);
    // The size menu opens under its chip with one row per size.
    assert_eq!(l.size_menu.origin.x, l.size_chip.origin.x);
    assert!(l.size_menu.origin.y > bottom(l.size_chip));
    assert!(l.size_rows.iter().all(|r| r.size.x > 0.0));
}

#[test]
fn narrow_window_collapses_to_the_rail_and_three_columns() {
    let l = home_layout(input(860.0, 8, RecentView::Grid));
    assert!(l.rail);
    assert_eq!(l.sidebar.size.x, RAIL_W);
    assert_eq!(l.recent_header.size.x, 860.0 - RAIL_W - 40.0);
    assert_eq!(l.column.size.x, 720.0);
    // Chips that no longer fit one row wrap to a second.
    let tight = home_layout(input(560.0, 0, RecentView::Grid));
    assert_eq!(tight.chips[0].origin.x, tight.column.origin.x);
    assert!(tight.chips[5].origin.y > tight.chips[0].origin.y);
    // Three Recent columns: eight files make three rows.
    let first_row_y = l.recent_items[0].origin.y;
    assert_eq!(
        l.recent_items
            .iter()
            .filter(|r| r.origin.y == first_row_y)
            .count(),
        3
    );
    assert!(l.recent_items[6].origin.y > l.recent_items[3].origin.y);
}

#[test]
fn import_links_wrap_and_stay_in_the_column() {
    for w in [360.0, 480.0, 640.0, 1440.0] {
        let l = home_layout(input(w, 0, RecentView::Grid));
        for link in l.imports.iter().chain(&l.chips) {
            assert!(link.origin.x >= l.column.origin.x);
            assert!(right(*link) <= right(l.column) + 0.01, "{w}: {link:?}");
        }
        for pair in l.imports.windows(2) {
            let beside = pair[1].origin.x >= right(pair[0]);
            assert!(beside || pair[1].origin.y >= bottom(pair[0]));
        }
        assert!(l.recent_header.origin.y > bottom(l.imports[3]));
    }
}

/// A long model name never runs over the size beside it.
#[test]
fn a_long_model_name_gives_way_to_the_size() {
    for w in [420.0, 560.0, 1440.0] {
        let l = home_layout(HomeLayoutInput {
            model_label: "A model with a very long name indeed · A provider",
            ..input(w, 0, RecentView::Grid)
        });
        assert!(l.model_chip.origin.x >= right(l.size_chip), "{w}");
    }
}

#[test]
fn empty_state_replaces_the_grid_and_hides_the_toggle() {
    let l = home_layout(input(1440.0, 0, RecentView::Grid));
    assert!(l.recent_items.is_empty());
    assert!(l.recent_frame.size.y > 0.0);
    assert_eq!(l.view_grid.size.x, 0.0);
    assert_eq!(l.view_list.size.x, 0.0);
}

#[test]
fn list_view_stacks_one_row_per_file_inside_its_frame() {
    let l = home_layout(input(1440.0, 6, RecentView::List));
    assert_eq!(l.recent_items.len(), 6);
    for pair in l.recent_items.windows(2) {
        assert_eq!(pair[1].origin.y - pair[0].origin.y, LIST_ROW_H + 1.0);
    }
    assert!((bottom(l.recent_items[5]) - bottom(l.recent_frame)).abs() < 0.5);
}

#[test]
fn recent_lists_at_most_eight_files() {
    let l = home_layout(input(1440.0, 20, RecentView::Grid));
    assert_eq!(l.recent_items.len(), de_editor_core::HOME_RECENT_MAX);
}

#[test]
fn scrolling_moves_the_column_but_not_the_chrome() {
    let base = input(1440.0, 8, RecentView::Grid);
    let max = home_max_scroll(HomeLayoutInput {
        viewport_h: 600.0,
        ..base
    });
    assert!(max > 0.0, "eight files overflow a 600 px window");
    let still = home_layout(HomeLayoutInput {
        viewport_h: 600.0,
        ..base
    });
    let scrolled = home_layout(HomeLayoutInput {
        viewport_h: 600.0,
        scroll_y: max,
        ..base
    });
    assert_eq!(scrolled.composer.origin.y, still.composer.origin.y - max);
    assert_eq!(scrolled.new_file, still.new_file);
    assert_eq!(scrolled.mcp_card, still.mcp_card);
    let last = scrolled.recent_items.last().copied().unwrap();
    assert!(bottom(last) <= 600.0, "the last row is reachable");
}
