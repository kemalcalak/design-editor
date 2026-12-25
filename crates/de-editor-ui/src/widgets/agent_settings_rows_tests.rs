use super::*;
use crate::widgets::chrome_density::enter;
use crate::widgets::test_family_gap_backend::FamilyGapBackend;
use de_editor_core::chrome_metrics::ChromeDensity;

#[test]
fn both_row_shapes_centre_their_ink_in_their_own_box() {
    for density in ChromeDensity::ALL {
        let _scope = enter(density);
        let label = row_label_font();
        let top = row_label_baseline(RowLines::One) - label * ASCENT_RATIO;
        let bottom =
            row_height(RowLines::One) - (row_label_baseline(RowLines::One) + label * DESCENT_RATIO);
        assert!((top - bottom).abs() < 0.01, "{density:?} one line");
        let top = row_label_baseline(RowLines::Two) - label * ASCENT_RATIO;
        let bottom = row_height(RowLines::Two)
            - (row_second_line_baseline() + ROW_DESC_FONT * DESCENT_RATIO);
        assert!((top - bottom).abs() < 0.01, "{density:?} two lines");
        assert!(top > 0.0);
    }
}

#[test]
fn the_two_lines_of_a_two_line_row_never_touch() {
    for density in ChromeDensity::ALL {
        let _scope = enter(density);
        let label_bottom = row_label_baseline(RowLines::Two) + row_label_font() * DESCENT_RATIO;
        let desc_top = row_second_line_baseline() - ROW_DESC_FONT * ASCENT_RATIO;
        assert!(desc_top - label_bottom >= ROW_LINE_GAP - 0.01);
    }
}

#[test]
fn fit_text_measures_in_the_family_it_will_be_drawn_in() {
    let mut backend = FamilyGapBackend::default();
    let mut cx = PaintCx {
        backend: &mut backend,
    };
    let fitted = fit_text(&mut cx, &"A".repeat(200), 100.0, 13.0);
    assert!(fitted.ends_with('…'), "an over-wide line must ellipsize");
    let painted = cx
        .backend
        .measure_text_family(&fitted, 13.0, SETTINGS_FONT_FAMILY);
    assert!(painted <= 100.0, "{painted} px in a 100 px column");
}

#[test]
fn described_rows_and_status_rows_share_one_rhythm() {
    let theme = Theme::dark();
    let row = Rect::xywh(0.0, 0.0, 400.0, row_height(RowLines::Two));
    let mut a = FamilyGapBackend::default();
    let mut cx = PaintCx { backend: &mut a };
    paint_row_label(&mut cx, &theme, row, "Label", Some("Description"), 0.0);
    let mut b = FamilyGapBackend::default();
    let mut cx = PaintCx { backend: &mut b };
    let ok = theme.status_success;
    paint_row_status(&mut cx, &theme, row, 0.0, "Label", "Running", ok, 0.0);
    for line in 0..2 {
        assert_eq!(a.runs[line].origin.y, b.runs[line].origin.y, "line {line}");
    }
}
