//! The chrome #476 moved off per-character estimates: the left rail's tab
//! row, the Git panel's branch pill and branch-menu footer, and the
//! Components tab's pills and buttons, in all 15 locales. Paint starts from an empty label cache, as
//! the first frame does; each painted box and label is then checked against
//! the rect the backend-less hit-test resolves.

use de_editor_core::uikit::builtin_starter_kit;
use de_editor_core::{EditorState, GitPanelState, LeftPanelTab};
use de_i18n::Locale;

use super::{assert_drawn_as_measured, JIAN_COMPONENT_FAMILY};
use crate::widgets::component_browser_panel::{ComponentBrowserHit, ComponentBrowserPanel, PAD};
use crate::widgets::component_browser_pills::PILL_PAD_X;
use crate::widgets::editor_state_ext::theme_for;
use crate::widgets::git_panel::{GitPanel, GitPanelHit};
use crate::widgets::git_panel_menus::branch_picker::FOOTER_PAD_X;
use crate::widgets::label_fit_test_support::{assert_centred, assert_inside, run_in};
use crate::widgets::label_widths::reset;
use crate::widgets::slides_panel_flow::{tab_row, tab_row_desc};
use crate::widgets::test_family_gap_backend::FamilyGapBackend;
use crate::widgets::text_metrics::CHROME_FONT_FAMILY;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};

/// Every tab, in row order; Slides only exists on a page with a frame.
const TABS: [LeftPanelTab; 5] = [
    LeftPanelTab::Chat,
    LeftPanelTab::Layers,
    LeftPanelTab::Components,
    LeftPanelTab::Images,
    LeftPanelTab::Slides,
];

/// A document whose page holds one frame, so all five tabs are offered.
fn five_tab_state(locale: Locale) -> EditorState {
    let source = r#"{"version":"1.0.0","children":[
        {"type":"frame","id":"slide-1","name":"Cover","x":0,"y":0,"width":1920,"height":1080}
    ]}"#;
    let document = jian_ops_schema::load_str(source).expect("fixture").value;
    let mut state = EditorState::from_document(document);
    state.editor_ui.locale = locale;
    state
}

/// `rect` was painted as a filled box, to the pixel.
#[track_caller]
fn assert_painted_box(backend: &FamilyGapBackend, rect: Rect, what: &str) {
    assert!(
        backend.round_fills.contains(&rect),
        "{what}: the hit box {rect:?} is not a painted box; painted {:?}",
        backend.round_fills
    );
}

/// Points just inside `rect`'s left and right edges.
fn edges(rect: Rect) -> [Point2D; 2] {
    let y = rect.origin.y + rect.size.y / 2.0;
    [
        Point2D::new(rect.origin.x + 0.5, y),
        Point2D::new(rect.origin.x + rect.size.x - 0.5, y),
    ]
}

#[test]
fn the_active_tab_is_hit_where_it_is_painted_from_the_first_frame() {
    for locale in Locale::ALL {
        for active in TABS {
            for width in [240.0, 440.0] {
                let mut state = five_tab_state(locale);
                state.editor_ui.slides_panel.tab = active;
                let rail = Rect::xywh(0.0, 48.0, width, 600.0);
                let what = format!("rail tabs {locale:?} {active:?} at {width}");
                let desc = tab_row_desc(&state);
                assert!(desc.slides_available, "{what}");
                let theme = theme_for(&state.editor_ui);
                let backend = assert_drawn_as_measured(&what, &[], |cx| {
                    // Resolved before anything is measured, as the host does.
                    let tabs = tab_row(&state, rail).expect("tab row");
                    tabs.paint(cx, &theme, None, &desc);
                    rail
                });
                let tabs = tab_row(&state, rail).expect("tab row");
                // A host without an editor-owned chat shows Layers instead.
                let pill = tabs.rect_of(tabs.active);
                assert_painted_box(&backend, pill, &what);
                for point in edges(pill) {
                    assert_eq!(tabs.hit(point), Some(tabs.active.target()), "{what}");
                }
                let label = &backend.runs[0];
                assert_inside(label, pill, 0.0, &what);
                // Each tab takes what its predecessors left, so behind a
                // long active label at 240 px the last tabs can shrink to
                // nothing. That is older than #476 and kept: such a tab is
                // neither painted nor hit, and none passes the rail's edge.
                for tab in TABS {
                    let rect = tabs.rect_of(tab);
                    assert!(rect.origin.x + rect.size.x <= width, "{what} {tab:?}");
                    if rect.size.x > 0.0 {
                        assert_eq!(tabs.hit(edges(rect)[0]), Some(tab.target()), "{what}");
                    } else {
                        assert_eq!(width, 240.0, "{what}: {tab:?} has no room");
                        assert_ne!(tabs.hit(rect.origin), Some(tab.target()), "{what}");
                    }
                }
                if width == 440.0 {
                    assert_eq!(label.text, desc.label(tabs.active), "{what}");
                }

                // Switching tabs before the next paint reads real widths too.
                for next in TABS {
                    state.editor_ui.slides_panel.tab = next;
                    let switched = tab_row(&state, rail).expect("tab row");
                    let mut again = FamilyGapBackend::chrome_strict();
                    switched.paint(
                        &mut PaintCx {
                            backend: &mut again,
                        },
                        &theme,
                        None,
                        &desc,
                    );
                    assert_painted_box(&again, switched.rect_of(switched.active), &what);
                    // Only an ellipsized label measures its prefixes.
                    assert!(
                        again.measured.iter().all(|run| run.text.ends_with('…')),
                        "{what}: {:?}",
                        again.measured
                    );
                }
            }
        }
    }
}

#[test]
fn the_branch_pill_is_sized_from_its_painted_label() {
    // `None` is the translated "detached HEAD" fallback.
    let branches = [
        None,
        Some("main"),
        Some("WWWW-mmmm"),
        Some("设计-主页"),
        Some("feature/a-branch-name-far-longer-than-the-header-can-show"),
    ];
    for locale in Locale::ALL {
        for branch in branches {
            let mut state = EditorState::new();
            state.editor_ui.locale = locale;
            state.editor_ui.git_panel = GitPanelState {
                open: true,
                in_repo: true,
                branch: branch.map(str::to_string),
                // The hover wash is the button's painted box.
                branch_button_hovered: true,
                ..GitPanelState::default()
            };
            let panel = GitPanel::for_editor(&state).expect("open");
            let rect = Rect::xywh(0.0, 0.0, panel.panel_width(), panel.height());
            let what = format!("branch pill {locale:?} {branch:?}");
            // Painted directly: the commit box below the header has a
            // fixed-width button this check is not about.
            reset();
            let mut backend = FamilyGapBackend::chrome_strict();
            panel.paint(
                &mut PaintCx {
                    backend: &mut backend,
                },
                rect,
            );
            let pill = panel.ready_branch_rect(rect);
            assert_painted_box(&backend, pill, &what);
            for point in edges(pill) {
                assert_eq!(
                    panel.hit_test(rect, point),
                    Some(GitPanelHit::BranchPicker),
                    "{what}"
                );
            }
            // Glyph + gap on the left, the chevron on the right.
            let label_box = Rect::xywh(
                pill.origin.x + 18.0,
                pill.origin.y,
                pill.size.x - 18.0 - 14.0,
                pill.size.y,
            );
            let label = backend
                .runs
                .iter()
                .find(|run| (run.origin.x - label_box.origin.x).abs() < 0.01)
                .unwrap_or_else(|| panic!("{what}: no label painted"));
            assert_inside(label, label_box, 0.0, &what);
            assert_eq!(
                backend.styles_measured_for(&label.text),
                [(CHROME_FONT_FAMILY, label.font_weight)],
                "{what}"
            );
            let (pull, _, _) = panel.ready_header_buttons(rect);
            assert!(pill.origin.x + pill.size.x <= pull.origin.x, "{what}");
            if branch.is_some_and(|name| name.len() < 20) {
                assert_eq!(Some(label.text.as_str()), branch, "{what}");
            }
        }
    }
}

#[test]
fn the_branch_menus_footer_is_hit_where_it_is_painted() {
    for locale in Locale::ALL {
        let mut state = EditorState::new();
        state.editor_ui.locale = locale;
        state.editor_ui.git_panel = GitPanelState {
            open: true,
            in_repo: true,
            branch: Some("main".into()),
            branches: vec!["main".into(), "feature".into()],
            branch_picker_open: true,
            ..GitPanelState::default()
        };
        let panel = GitPanel::for_editor(&state).expect("open");
        let rect = Rect::xywh(0.0, 0.0, panel.panel_width(), panel.height());
        let what = format!("branch menu footer {locale:?}");
        reset();
        let mut backend = FamilyGapBackend::chrome_strict();
        panel.paint_branch_picker(
            &mut PaintCx {
                backend: &mut backend,
            },
            rect,
        );
        let menu = panel.branch_picker_panel(rect);
        let (create, merge) = panel.branch_footer_rects(menu);
        assert!(create.origin.x >= menu.origin.x, "{what}: {create:?}");
        assert!(create.origin.x + create.size.x <= merge.origin.x, "{what}");
        for (button, key, hit) in [
            (
                create,
                "git.branch.createAction",
                GitPanelHit::BranchCreateMode,
            ),
            (
                merge,
                "git.branch.mergeAction",
                GitPanelHit::BranchMergeMode,
            ),
        ] {
            let text = crate::i18n::translate(locale, key);
            // No box is painted: the click area is the label plus an even
            // padding.
            let label = backend
                .runs
                .iter()
                .find(|run| (run.origin.x - button.origin.x - FOOTER_PAD_X).abs() < 0.01)
                .unwrap_or_else(|| panic!("{what}: {key} is not painted in {button:?}"));
            assert_inside(label, button, FOOTER_PAD_X, &what);
            if label.text == text {
                assert_centred(label, button, &what);
            } else {
                // Only a merge label the popover has no room for is cut.
                assert_eq!(key, "git.branch.mergeAction", "{what}");
                assert!(label.text.ends_with('…'), "{what}: {label:?}");
                assert!(create.origin.x < menu.origin.x + 12.0, "{what}");
            }
            assert_eq!(
                backend.styles_measured_for(&label.text),
                [(CHROME_FONT_FAMILY, label.font_weight)],
                "{what}"
            );
            for point in edges(button) {
                assert_eq!(panel.hit_test(rect, point), Some(hit), "{what}");
            }
        }
    }
}

#[test]
fn component_pills_and_buttons_hold_their_labels() {
    for locale in Locale::ALL {
        let mut state = EditorState::new();
        state.editor_ui.locale = locale;
        state.editor_ui.open_components_tab();
        let mut imported = builtin_starter_kit();
        imported.id = "imported".into();
        imported.name = "An imported kit whose name runs past its row".into();
        imported.built_in = false;
        state.ui_kits.push(imported);
        // Another kit than "All": the dropdown paints its label in jian's
        // face, and "All" is also a pill, painted in the chrome face.
        state.editor_ui.component_browser_kit_id = Some("imported".into());
        state.editor_ui.component_browser_confirm_delete_kit = Some("imported".into());
        let t = |key| crate::i18n::translate(locale, key);

        for width in [240.0, 320.0] {
            let rail = Rect::xywh(0.0, 0.0, width, 760.0);
            let panel = ComponentBrowserPanel::for_editor(&state).expect("tab on show");
            let what = format!("components tab {locale:?} at {width}");
            let backend = assert_drawn_as_measured(&what, &[JIAN_COMPONENT_FAMILY], |cx| {
                panel.paint(cx, rail);
                rail
            });

            for (pill, category) in panel.pill_rects(rail) {
                assert_painted_box(&backend, pill, &what);
                assert!(pill.origin.x + pill.size.x <= width - PAD + 0.01, "{what}");
                let label = backend
                    .runs
                    .iter()
                    .find(|run| {
                        run.origin.x == pill.origin.x + PILL_PAD_X
                            && run.origin.y > pill.origin.y
                            && run.origin.y < pill.origin.y + pill.size.y
                    })
                    .unwrap_or_else(|| panic!("{what}: {category:?} has no label"));
                assert_eq!(label.text, panel.label_for(category), "{what}");
                assert_inside(label, pill, PILL_PAD_X, &what);
                assert_centred(label, pill, &what);
                for point in edges(pill) {
                    assert_eq!(
                        panel.hit_test(rail, point),
                        Some(ComponentBrowserHit::SelectCategory(category)),
                        "{what}"
                    );
                }
            }

            // The "Kit:" label ends before the dropdown it names.
            let dropdown = panel.kit_dropdown_rect(rail);
            let kit = run_in(&backend, t("componentBrowser.kit"), dropdown, &what);
            assert!(kit.right_edge() <= dropdown.origin.x, "{what}");
            assert!(dropdown.size.x > 60.0, "{what}: {dropdown:?}");

            let row = panel.imported_row_rects(rail)[0];
            let (delete, cancel) = panel.confirm_rects(rail, row);
            for (button, key) in [(delete, "common.delete"), (cancel, "common.cancel")] {
                assert_painted_box(&backend, button, &what);
                assert_centred(run_in(&backend, t(key), button, &what), button, &what);
            }
            // The kit's name gives way to the buttons.
            let name = backend
                .runs
                .iter()
                .find(|run| {
                    run.origin.x == PAD
                        && run.origin.y > row.origin.y
                        && run.origin.y < row.origin.y + row.size.y
                })
                .unwrap_or_else(|| panic!("{what}: no kit name"));
            assert_eq!(name.family, CHROME_FONT_FAMILY);
            assert!(name.right_edge() <= delete.origin.x, "{what}: {name:?}");
        }
    }
}
