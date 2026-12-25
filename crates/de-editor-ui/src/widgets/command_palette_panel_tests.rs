use de_editor_core::command_palette::{
    command_palette_move, command_palette_text, PaletteField, PaletteHover, PaletteMode,
    PaletteOutcome,
};
use de_editor_core::{EditorState, NodeId};
use serde_json::json;

use super::command_palette_flow as flow;
use super::command_palette_panel::{CommandPaletteHit, CommandPalettePanel};
use crate::widgets::test_capture_backend::CaptureBackend;
use crate::widgets::PaintCx;
use crate::Point2D;

const VW: f32 = 1200.0;
const VH: f32 = 800.0;

fn state(mode: PaletteMode) -> EditorState {
    let doc = json!({"version": "1.0.0", "pages": [
        {"id": "p1", "name": "Home", "children": [
            {"type": "text", "id": "a", "name": "Title", "content": "Sign in"}
        ]},
        {"id": "p2", "name": "Checkout", "children": [
            {"type": "text", "id": "b", "name": "Pay", "content": "Sign in to pay"}
        ]}
    ]});
    let mut state = EditorState::from_document(
        jian_ops_schema::load_str(&doc.to_string())
            .expect("fixture")
            .value,
    );
    state.toggle_command_palette(mode, 0);
    state
}

fn type_text(state: &mut EditorState, text: &str) {
    for c in text.chars() {
        command_palette_text(state, c, 0);
    }
}

fn row_centre(state: &EditorState, index: usize) -> Point2D {
    let panel = CommandPalettePanel::for_editor(state).expect("open");
    let rect = panel.rect(VW, VH);
    let row = panel.row_rect(rect, index);
    Point2D::new(rect.origin.x + 40.0, row.origin.y + row.size.y / 2.0)
}

#[test]
fn hit_test_covers_query_rows_replace_and_scrim() {
    let mut state = state(PaletteMode::FindLayers);
    type_text(&mut state, "sign");
    let panel = CommandPalettePanel::for_editor(&state).expect("open");
    let rect = panel.rect(VW, VH);
    let query = panel.query_rect(rect);
    assert_eq!(
        panel.hit_test(
            rect,
            Point2D::new(query.origin.x + 80.0, query.origin.y + 20.0)
        ),
        CommandPaletteHit::Query
    );
    let replace = panel
        .replace_rect(rect)
        .expect("find mode has a replace row");
    assert_eq!(
        panel.hit_test(
            rect,
            Point2D::new(replace.origin.x + 80.0, replace.origin.y + 20.0)
        ),
        CommandPaletteHit::Replace
    );
    let button = panel.replace_all_rect(rect).unwrap();
    assert_eq!(
        panel.hit_test(
            rect,
            Point2D::new(button.origin.x + 4.0, button.origin.y + 4.0)
        ),
        CommandPaletteHit::ReplaceAll
    );
    assert_eq!(
        panel.hit_test(rect, row_centre(&state, 1)),
        CommandPaletteHit::Row(1)
    );
    assert_eq!(
        panel.hit_test(rect, Point2D::new(5.0, VH - 5.0)),
        CommandPaletteHit::Outside
    );
    // Commands mode has no replace row.
    let commands = self::state(PaletteMode::Commands);
    let panel = CommandPalettePanel::for_editor(&commands).unwrap();
    assert!(panel.replace_rect(panel.rect(VW, VH)).is_none());
}

#[test]
fn a_row_click_selects_and_frames_its_match_on_another_page() {
    let mut state = state(PaletteMode::FindLayers);
    type_text(&mut state, "pay");
    let point = row_centre(&state, 0);
    let outcome = flow::press(&mut state, VW, VH, point, 0);
    assert_eq!(outcome, Some(PaletteOutcome::Frame(vec![NodeId::new("b")])));
    assert_eq!(state.ui.active_page_index, 1);
    assert!(!state.command_palette_open());
    assert_eq!(flow::press(&mut state, VW, VH, point, 0), None);
}

#[test]
fn the_scrim_closes_and_fields_take_focus() {
    let mut state = state(PaletteMode::FindLayers);
    let panel = CommandPalettePanel::for_editor(&state).unwrap();
    let replace = panel.replace_rect(panel.rect(VW, VH)).unwrap();
    let point = Point2D::new(replace.origin.x + 60.0, replace.origin.y + 10.0);
    assert_eq!(
        flow::press(&mut state, VW, VH, point, 0),
        Some(PaletteOutcome::Nothing)
    );
    assert_eq!(
        state.editor_ui.command_palette.as_ref().unwrap().field,
        PaletteField::Replace
    );
    assert_eq!(
        flow::press(&mut state, VW, VH, Point2D::new(4.0, VH - 4.0), 0),
        Some(PaletteOutcome::Nothing)
    );
    assert!(!state.command_palette_open());
}

#[test]
fn hover_tints_and_wheel_scrolls_the_rows() {
    let mut state = state(PaletteMode::Commands);
    let point = row_centre(&state, 2);
    assert!(flow::hover(&mut state, VW, VH, point));
    assert_eq!(
        state.editor_ui.command_palette.as_ref().unwrap().hover,
        Some(PaletteHover::Row(2))
    );
    assert!(!flow::hover(&mut state, VW, VH, point), "unchanged");
    assert_eq!(
        flow::scroll(&mut state, point.x, point.y, -60.0, VW, VH),
        Some(true)
    );
    assert!(
        state
            .editor_ui
            .command_palette
            .as_ref()
            .unwrap()
            .scroll
            .offset
            > 0.0
    );
    assert_eq!(flow::scroll(&mut state, 2.0, 2.0, -60.0, VW, VH), None);
}

#[test]
fn paint_shows_chords_highlight_and_summary() {
    let mut state = state(PaletteMode::Commands);
    type_text(&mut state, "undo");
    command_palette_move(&mut state, 1);
    let panel = CommandPalettePanel::for_editor(&state).unwrap();
    let rect = panel.rect(VW, VH);
    let mut backend = CaptureBackend::default();
    panel.paint_at(
        &mut PaintCx {
            backend: &mut backend,
        },
        rect,
        0,
    );
    let texts: Vec<&str> = backend.texts.iter().map(|(t, _)| t.as_str()).collect();
    assert!(texts.contains(&"Undo"), "{texts:?}");
    let undo_chord = de_editor_core::command_palette::PaletteCommand::Undo.chord();
    let keys: Vec<&str> = crate::widgets::command_palette_icons::chord_keys(undo_chord).collect();
    assert!(keys.len() > 1 && keys.iter().all(|key| texts.contains(key)));
    assert!(texts.contains(&"esc"));
    assert!(texts.contains(&"Edit"), "the group's caption");
    assert!(texts.contains(&"Ask the agent"));
    // The highlighted row (index 1) carries the wash.
    assert!(!backend.round_fills.is_empty());

    let mut find = self::state(PaletteMode::FindLayers);
    type_text(&mut find, "sign");
    let panel = CommandPalettePanel::for_editor(&find).unwrap();
    let mut backend = CaptureBackend::default();
    panel.paint_at(
        &mut PaintCx {
            backend: &mut backend,
        },
        panel.rect(VW, VH),
        0,
    );
    let texts: Vec<&str> = backend.texts.iter().map(|(t, _)| t.as_str()).collect();
    assert!(texts.contains(&"2 matches · on 2 pages"), "{texts:?}");
    assert!(texts.contains(&"Checkout"), "a match shows its page");
}

/// Every row's centre hits that row and a caption hits none, scrolled or
/// not, at both densities.
#[test]
fn rows_and_captions_hit_where_they_are_drawn() {
    use de_editor_core::chrome_metrics::ChromeDensity;
    for density in ChromeDensity::ALL {
        for scroll in [0.0, 75.0, 10_000.0] {
            let mut state = state(PaletteMode::Commands);
            state.editor_ui.set_chrome_density(density);
            let palette = state.editor_ui.command_palette.as_mut().unwrap();
            palette.scroll.offset = scroll;
            let count = palette.rows.len();
            let panel = CommandPalettePanel::for_editor(&state).unwrap();
            let rect = panel.rect(VW, VH);
            let window = panel.rows_rect(rect);
            let mut seen = 0;
            for index in 0..count {
                let row = panel.row_rect(rect, index);
                let centre = Point2D::new(row.origin.x + 40.0, row.origin.y + row.size.y / 2.0);
                if window.contains(centre) {
                    seen += 1;
                    assert_eq!(panel.hit_test(rect, centre), CommandPaletteHit::Row(index));
                }
                let caption = Point2D::new(centre.x, row.origin.y - 10.0);
                let starts = state
                    .editor_ui
                    .command_palette
                    .as_ref()
                    .unwrap()
                    .starts_group(index);
                if starts && window.contains(caption) {
                    assert_eq!(panel.hit_test(rect, caption), CommandPaletteHit::Inside);
                }
            }
            assert!(seen >= 8, "{density:?} {scroll}: {seen}");
        }
    }
}

/// No text leaves its row or runs into the keys, whatever the language, in
/// the narrowest card too.
#[test]
fn rows_fit_the_card_in_every_language() {
    use crate::widgets::label_fit_test_support::fresh_backend;
    use de_editor_core::chrome_metrics::ChromeDensity;
    for locale in de_i18n::Locale::ALL {
        for (density, viewport) in [
            (ChromeDensity::Compact, 360.0),
            (ChromeDensity::Comfortable, VW),
        ] {
            let mut state = state(PaletteMode::Commands);
            state.editor_ui.locale = locale;
            state.editor_ui.set_chrome_density(density);
            state.set_single_selection(NodeId::new("a"));
            type_text(&mut state, "a rather long request for the agent, longer than one row can ever show in the card");
            for typed in [true, false] {
                if !typed {
                    state.close_command_palette();
                    state.toggle_command_palette(PaletteMode::Commands, 0);
                }
                let panel = CommandPalettePanel::for_editor(&state).unwrap();
                let rect = panel.rect(viewport, VH);
                let mut backend = fresh_backend();
                panel.paint_at(
                    &mut PaintCx {
                        backend: &mut backend,
                    },
                    rect,
                    0,
                );
                let rows = panel.rows_rect(rect);
                let runs: Vec<_> = backend
                    .runs
                    .iter()
                    .filter(|run| run.origin.y > rows.origin.y)
                    .collect();
                for a in &runs {
                    for b in &runs {
                        let same_row = (a.origin.y - b.origin.y).abs() < 8.0;
                        if same_row && a.origin.x < b.origin.x {
                            assert!(
                                a.right_edge() <= b.origin.x + 0.5,
                                "{locale:?} {density:?}: {:?} runs into {:?}",
                                a.text,
                                b.text
                            );
                        }
                    }
                }
                for run in runs {
                    assert!(run.right_edge() <= rect.origin.x + rect.size.x - 6.0);
                }
            }
        }
    }
}
