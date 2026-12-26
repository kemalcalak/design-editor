//! "Chat text size" (#402): the same size is laid out, painted and hit.

use super::*;
use crate::widgets::test_family_gap_backend::{FamilyGapBackend, PaintedRun};
use crate::widgets::{AIChatHit, AIChatPlaceholder, PaintCx, Widget};
use crate::{Point2D, Rect};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::{ChatMessage, EditorState};

const PANEL: Rect = Rect::xywh(0.0, 0.0, 360.0, 640.0);
const ASKED: &str = "Make the pricing section calmer and give every plan the same height";

fn state(size: ChatTextSize, density: ChromeDensity) -> EditorState {
    let mut state = EditorState::default();
    state.editor_ui.chrome_density = density;
    state.editor_ui.prefs.chat_text_size = size;
    state.chat.messages.push(ChatMessage::user(ASKED));
    state.chat.input.set_text("Then the footer");
    state.editor_ui.sidebar_open = true;
    state.editor_ui.slides_panel.tab = de_editor_core::LeftPanelTab::Chat;
    state
}

fn painted(state: &EditorState) -> Vec<PaintedRun> {
    let mut backend = FamilyGapBackend::default();
    let panel = AIChatPlaceholder::from_editor(state);
    panel.paint(
        &mut PaintCx {
            backend: &mut backend,
        },
        PANEL,
    );
    backend.runs
}

fn run<'a>(runs: &'a [PaintedRun], start: &str) -> &'a PaintedRun {
    let found = runs.iter().find(|run| run.text.starts_with(start));
    found.unwrap_or_else(|| panic!("{start} is painted"))
}

#[test]
fn both_texts_grow_and_a_press_lands_where_they_are_painted() {
    for density in ChromeDensity::ALL {
        let mut before = 0.0;
        for (size, message) in ChatTextSize::ALL.into_iter().zip([13.0, 14.0, 16.0]) {
            let state = state(size, density);
            let runs = painted(&state);
            let draft = density.metrics().chat_input_size + message - 13.0;
            assert_eq!(run(&runs, "Make the").font_size, message, "{size:?}");
            assert_eq!(run(&runs, "Then the").font_size, draft, "{size:?}");

            // The message wraps to its bubble, line under line.
            let lines: Vec<_> = runs
                .iter()
                .filter(|run| run.text.len() > 3 && ASKED.contains(run.text.trim()))
                .collect();
            assert!(lines.len() > 1, "{size:?}");
            let step = lines[1].origin.y - lines[0].origin.y;
            assert!(step > message, "{size:?}: lines are {step} apart");
            assert!(step > before, "{size:?}: taller than the size before");
            before = step;

            // A press on the second line picks the text painted there.
            let at = Point2D::new(lines[1].origin.x + 1.0, lines[1].origin.y - 3.0);
            let hit = AIChatPlaceholder::from_editor(&state).hit_test(PANEL, at);
            let second = ASKED.find(lines[1].text.trim()).expect("a line of it");
            match hit {
                Some(AIChatHit::SelectTranscriptText(_, offset)) => {
                    assert_eq!(offset, second, "{size:?}")
                }
                other => panic!("{size:?}: {other:?}"),
            }
        }
    }
}

/// The kept layout is the size's own: switching back and forth never paints
/// one size on the other's lines.
#[test]
fn a_kept_layout_never_crosses_sizes() {
    let at = |size| {
        let runs = painted(&state(size, ChromeDensity::Compact));
        run(&runs, "Then the").origin.y
    };
    let lines = |size| {
        let runs = painted(&state(size, ChromeDensity::Compact));
        let of_message = |run: &&PaintedRun| ASKED.contains(run.text.trim());
        let ys = runs.iter().filter(of_message).map(|run| run.origin.y);
        ys.collect::<Vec<_>>()
    };
    let small = (at(ChatTextSize::Small), lines(ChatTextSize::Small));
    let large = (at(ChatTextSize::Large), lines(ChatTextSize::Large));
    assert_ne!(small.1, large.1);
    assert_eq!(small, (at(ChatTextSize::Small), lines(ChatTextSize::Small)));
}

/// The composer over the canvas follows it too: a draft that fits its one
/// line at the small size may need two at the large one.
#[test]
fn the_composer_wraps_its_draft_at_the_size() {
    let heights = ChatTextSize::ALL.map(|size| {
        let mut state = state(size, ChromeDensity::Compact);
        state.editor_ui.sidebar_open = false;
        state.chat.input.set_text(ASKED);
        let panel = AIChatPlaceholder::from_editor(&state);
        let rect = Rect::xywh(0.0, 0.0, 420.0, 400.0);
        panel.composer_layout(rect).card.size.y
    });
    assert!(heights[0] < heights[2], "{heights:?}");
}
