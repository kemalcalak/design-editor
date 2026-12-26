//! The file pill and the canvas action group are hit-tested at the size
//! they are painted at, in every locale (#440).

use crate::widgets::canvas_actions::CanvasActions;
use crate::widgets::chrome_hit::ChromeHit;
use crate::widgets::file_pill::FilePill;
use crate::widgets::host_canvas_geometry::{chrome_hit_at, chrome_layout, measured_chrome_layout};
use crate::widgets::label_fit_test_support::{assert_centred, assert_inside, fresh_backend, run};
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::text_metrics::measure_chrome_weighted;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};
use de_editor_core::{EditorState, Locale};

const VIEWPORT: (f32, f32) = (1600.0, 900.0);

fn state(locale: Locale, dirty: bool) -> EditorState {
    let mut state = EditorState::default();
    state.editor_ui.locale = locale;
    state.editor_ui.file_name_display = Some("pricing page.de".to_string());
    state.editor_ui.document_dirty = dirty;
    // The widths below are written out for the wider density.
    state
        .editor_ui
        .set_chrome_density(de_editor_core::chrome_metrics::ChromeDensity::Comfortable);
    state
}

fn mid_y(rect: Rect) -> f32 {
    rect.origin.y + rect.size.y / 2.0
}

#[test]
fn paint_and_hit_test_agree_in_every_locale() {
    for locale in Locale::ALL {
        for dirty in [false, true] {
            let state = state(locale, dirty);
            let ui = &state.editor_ui;
            let mut backend = fresh_backend();
            let (w, h) = VIEWPORT;
            let measured = measured_chrome_layout(&state, w, h, &mut backend);
            assert_eq!(chrome_layout(&state, w, h), measured, "{locale:?}");
            let pill_layout = measured.file_pill.expect("the pill fits");
            let actions_layout = measured.actions.expect("the group fits");
            let pill = FilePill::for_editor(&state);
            let actions = CanvasActions::for_editor_ui(ui);
            {
                let mut cx = PaintCx {
                    backend: &mut backend,
                };
                pill.paint_layout(&mut cx, &pill_layout);
                actions.paint_layout(&mut cx, &actions_layout);
            }
            let what = format!("{locale:?} dirty={dirty}");

            let name = run(&backend, &pill.file_name, &what);
            assert_inside(name, pill_layout.name, 4.0, &what);
            assert_eq!(pill_layout.save.is_some(), dirty, "{what}");
            let page = pill_layout.page.expect("there is room for the page");
            assert_inside(run(&backend, &pill.page_name, &what), page, 4.0, &what);
            let export = run(&backend, actions.label_export, &what);
            assert_inside(export, actions_layout.export, 0.0, &what);
            assert_centred(export, actions_layout.export, &what);

            // The last pixel of each labelled box is still that control.
            for (rect, hit) in [
                (pill_layout.name, ChromeHit::ToggleFileMenu),
                (page, ChromeHit::TogglePageMenu),
                (actions_layout.status, ChromeHit::OpenAgentSettings),
                (actions_layout.export, ChromeHit::OpenExportDialog),
            ]
            .into_iter()
            .chain(pill_layout.save.map(|save| (save, ChromeHit::Save)))
            {
                let right = Point2D::new(rect.origin.x + rect.size.x - 0.5, mid_y(rect));
                assert_eq!(chrome_hit_at(&state, w, h, right), Some(hit), "{what}");
            }
        }
    }
}

/// The boxes follow the painted face: a family wider than the estimate
/// widens them, so no slack is needed to hold the label.
#[test]
fn the_boxes_are_exactly_as_wide_as_the_painted_labels() {
    let state = state(Locale::EnUs, true);
    let ui = &state.editor_ui;
    let mut backend = fresh_backend();
    let pill = FilePill::for_editor(&state);
    let layout = pill.layout_at(
        Point2D::ZERO,
        true,
        &mut LabelWidths::measuring(&mut backend),
    );
    let name_w = measure_chrome_weighted(&mut backend, &pill.file_name, 13.0, 700);
    // Name, unsaved dot, chevron, and 4 px of target on both ends.
    let name = layout.name.size.x;
    assert!((name - (name_w + 42.0)).abs() < 0.01, "{name} vs {name_w}");
    let page_w = measure_chrome_weighted(&mut backend, &pill.page_name, 13.0, 600);
    let page = layout.page.unwrap().size.x;
    assert!((page - (page_w + 28.0)).abs() < 0.01, "{page} vs {page_w}");

    let actions = CanvasActions::for_editor_ui(ui);
    let wide = actions.width(true, &mut LabelWidths::measuring(&mut backend));
    crate::widgets::label_widths::reset();
    let narrow = actions.width(
        true,
        &mut LabelWidths::measuring(
            &mut crate::widgets::test_family_gap_backend::FamilyGapBackend::uniform(),
        ),
    );
    assert!(wide > narrow, "{wide} vs {narrow}");
}

/// A long file name stops growing the pill at its cap and is ellipsized
/// inside it, the hit box still matching the paint.
#[test]
fn a_long_name_is_capped_and_fitted() {
    let mut state = state(Locale::EnUs, false);
    state.editor_ui.file_name_display =
        Some("an extremely long document name that cannot fit the pill.de".to_string());
    let mut backend = fresh_backend();
    let (w, h) = VIEWPORT;
    let layout = measured_chrome_layout(&state, w, h, &mut backend)
        .file_pill
        .unwrap();
    assert_eq!(layout.name.size.x, 220.0 + 8.0 + 12.0 + 8.0);
    let pill = FilePill::for_editor(&state);
    pill.paint_layout(
        &mut PaintCx {
            backend: &mut backend,
        },
        &layout,
    );
    let name = backend
        .runs
        .iter()
        .find(|run| run.text.ends_with('…'))
        .expect("ellipsized");
    assert_inside(name, layout.name, 4.0, "long name");
}

/// What gives way on a narrowing window: the action pill's spare width, then
/// the page's name, then the file pill. The buttons never do.
#[test]
fn a_narrow_window_drops_the_page_before_the_pill() {
    let state = state(Locale::EnUs, true);
    let mut backend = fresh_backend();
    let mut seen = Vec::new();
    for w in (300..=1000).rev().step_by(10) {
        let layout = measured_chrome_layout(&state, w as f32, 700.0, &mut backend);
        let step = match (layout.file_pill, layout.actions) {
            (Some(pill), Some(actions)) => {
                let pill_right = pill.rect.origin.x + pill.rect.size.x;
                assert!(pill_right < actions.rect.origin.x, "{w}");
                match (pill.page.is_some(), actions.rect.size.x >= 272.0) {
                    (true, true) => "all",
                    (true, false) => "tight",
                    (false, _) => "no page",
                }
            }
            (None, Some(_)) => "no pill",
            other => panic!("{w}: {other:?}"),
        };
        if seen.last() != Some(&step) {
            seen.push(step);
        }
    }
    assert_eq!(seen, ["all", "tight", "no page", "no pill"]);
}
