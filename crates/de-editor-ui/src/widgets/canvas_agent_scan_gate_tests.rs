//! Which empty shells of a generated frame get the scan wash.

use crate::layout_scene::{NodeKind, SceneNode};
use crate::widgets::canvas_generation_scan::generating_paint_sets;
use crate::{Color, Rect};
use de_editor_core::agent_indicators::AgentIndicators;

/// Pencil lights sections in WORK ORDER: while an earlier shell is
/// still empty, later regions (however large) stay plain; once it is
/// the first empty shell, even the dashboard's main column washes.
#[test]
fn dominant_empty_region_gets_no_scan_but_small_shells_do() {
    let mut sidebar = SceneNode::leaf("sidebar", NodeKind::Frame);
    sidebar.bounds = Rect::xywh(0.0, 0.0, 260.0, 900.0);
    let mut sidebar_child = SceneNode::leaf("nav", NodeKind::Frame);
    sidebar_child.bounds = Rect::xywh(0.0, 0.0, 260.0, 48.0);
    sidebar_child.fill = Some(Color::BLACK);
    sidebar.children = vec![sidebar_child];
    let mut main = SceneNode::leaf("main", NodeKind::Frame);
    main.bounds = Rect::xywh(260.0, 0.0, 1180.0, 900.0);
    let mut header_shell = SceneNode::leaf("header-shell", NodeKind::Frame);
    header_shell.bounds = Rect::xywh(0.0, 0.0, 1440.0, 90.0);
    let mut root = SceneNode::leaf("root", NodeKind::Frame);
    root.bounds = Rect::xywh(0.0, 0.0, 1440.0, 900.0);
    root.children = vec![header_shell, sidebar, main];
    let roots = vec![root];

    let mut ind = AgentIndicators::default();
    ind.run_active = true;
    ind.frames.insert(
        "root".into(),
        de_editor_core::agent_indicators::AgentTag {
            color: "#FF6B6B".into(),
            name: "Kiki".into(),
        },
    );
    let sets = generating_paint_sets(&roots, Some(&ind), 1_000).expect("active run");
    let ids = &sets.scan;
    assert!(
        !ids.contains("main"),
        "the dominant empty region stays plain background"
    );
    assert!(
        ids.contains("header-shell"),
        "a small full-width shell keeps the scan"
    );
    assert!(
        ids.contains("sidebar"),
        "a filled column is unaffected by the gate"
    );

    // Once the earlier shells fill, the big main column is ON DECK and
    // must wash — it is now where work happens (user report: the right
    // side jumped from plain black to finished content with no scan).
    let mut filled_header = SceneNode::leaf("header-shell", NodeKind::Frame);
    filled_header.bounds = Rect::xywh(0.0, 0.0, 1440.0, 90.0);
    let mut header_content = SceneNode::leaf("h-child", NodeKind::Rect);
    header_content.bounds = Rect::xywh(0.0, 0.0, 120.0, 32.0);
    header_content.fill = Some(Color::BLACK);
    filled_header.children = vec![header_content];
    let mut sidebar2 = SceneNode::leaf("sidebar", NodeKind::Frame);
    sidebar2.bounds = Rect::xywh(0.0, 0.0, 260.0, 900.0);
    // Filled through: the deck is GLOBAL in document order, so a still-
    // empty shell nested in the sidebar would legitimately outrank the
    // main column (it comes first in the fill order).
    let mut nav2 = SceneNode::leaf("nav2", NodeKind::Frame);
    let mut nav_content = SceneNode::leaf("nav2-child", NodeKind::Rect);
    nav_content.bounds = Rect::xywh(0.0, 0.0, 120.0, 32.0);
    nav_content.fill = Some(Color::BLACK);
    nav2.children = vec![nav_content];
    sidebar2.children = vec![nav2];
    let mut main2 = SceneNode::leaf("main", NodeKind::Frame);
    main2.bounds = Rect::xywh(260.0, 0.0, 1180.0, 900.0);
    let mut root2 = SceneNode::leaf("root", NodeKind::Frame);
    root2.bounds = Rect::xywh(0.0, 0.0, 1440.0, 900.0);
    root2.children = vec![filled_header, sidebar2, main2];
    let sets = generating_paint_sets(&[root2], Some(&ind), 1_000).expect("active run");
    let ids = &sets.scan;
    assert!(
        ids.contains("main"),
        "the main column washes once it is the first empty shell"
    );
}

/// The deck is GLOBAL to the generating root, in document (pre-order)
/// position — NOT per container. A per-container gate lit the root's
/// trailing bottom-nav shell while the model was still filling the
/// header nested inside the content wrapper (user report 2026-07-12:
/// the bottom band glowed and took the cursor first).
#[test]
fn deck_follows_document_order_across_containers_not_per_container() {
    let mut header = SceneNode::leaf("header", NodeKind::Frame);
    header.bounds = Rect::xywh(0.0, 60.0, 390.0, 80.0);
    let mut search = SceneNode::leaf("search", NodeKind::Frame);
    search.bounds = Rect::xywh(0.0, 150.0, 390.0, 60.0);
    let mut wrapper = SceneNode::leaf("wrapper", NodeKind::Frame);
    wrapper.bounds = Rect::xywh(0.0, 60.0, 390.0, 700.0);
    let mut existing_content = SceneNode::leaf("existing-content", NodeKind::Rect);
    existing_content.bounds = Rect::xywh(0.0, 220.0, 390.0, 100.0);
    existing_content.fill = Some(Color::BLACK);
    wrapper.children = vec![header, search, existing_content];

    let mut status = SceneNode::leaf("status", NodeKind::Frame);
    status.bounds = Rect::xywh(0.0, 0.0, 390.0, 44.0);
    let mut clock = SceneNode::leaf("clock", NodeKind::Rect);
    clock.bounds = Rect::xywh(0.0, 0.0, 64.0, 24.0);
    clock.fill = Some(Color::BLACK);
    status.children = vec![clock];
    let mut bottom_nav = SceneNode::leaf("bottom-nav", NodeKind::Frame);
    bottom_nav.bounds = Rect::xywh(0.0, 770.0, 390.0, 74.0);

    let mut root = SceneNode::leaf("root", NodeKind::Frame);
    root.bounds = Rect::xywh(0.0, 0.0, 390.0, 844.0);
    root.children = vec![status, wrapper, bottom_nav];

    let mut ind = AgentIndicators::default();
    ind.run_active = true;
    ind.frames.insert(
        "root".into(),
        de_editor_core::agent_indicators::AgentTag {
            color: "#FF6B6B".into(),
            name: "Fern".into(),
        },
    );
    let sets = generating_paint_sets(&[root], Some(&ind), 1_000).expect("active run");
    assert!(
        sets.scan.contains("header"),
        "the header is first in fill order — it is on deck"
    );
    assert!(
        sets.queued.contains("bottom-nav"),
        "the trailing nav shell shows a QUIET skeleton and waits, even \
         though it is its container's first empty child"
    );
    assert!(
        sets.queued.contains("search"),
        "a queued sibling of the deck keeps its skeleton, quietly"
    );
}

/// Work-order gate: only the FIRST empty shell in fill order is "on
/// deck" — a queued sibling shell must not glow while an earlier one
/// still awaits its content.
#[test]
fn only_the_first_empty_shell_in_fill_order_scans() {
    let mut shell_a = SceneNode::leaf("shell-a", NodeKind::Frame);
    shell_a.bounds = Rect::xywh(0.0, 0.0, 390.0, 200.0);
    let mut shell_b = SceneNode::leaf("shell-b", NodeKind::Frame);
    shell_b.bounds = Rect::xywh(0.0, 210.0, 390.0, 200.0);
    let mut root = SceneNode::leaf("root", NodeKind::Frame);
    root.bounds = Rect::xywh(0.0, 0.0, 390.0, 844.0);
    root.children = vec![shell_a, shell_b];
    let roots = vec![root];

    let mut ind = AgentIndicators::default();
    ind.run_active = true;
    ind.frames.insert(
        "root".into(),
        de_editor_core::agent_indicators::AgentTag {
            color: "#FF6B6B".into(),
            name: "Kiki".into(),
        },
    );
    let sets = generating_paint_sets(&roots, Some(&ind), 1_000).expect("active run");
    let ids = &sets.scan;
    assert!(ids.contains("shell-a"), "the on-deck shell scans");
    assert!(
        !ids.contains("shell-b"),
        "a queued later shell does not take the ACTIVE radar"
    );
    assert!(
        sets.queued.contains("shell-b"),
        "the queued shell still shows its skeleton — as a quiet wireframe"
    );
    assert!(
        !sets.queued.contains("shell-a"),
        "the on-deck shell is visible"
    );
}
