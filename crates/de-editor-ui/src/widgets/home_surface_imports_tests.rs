//! Import links read whole, in every language and down to the smallest
//! window (#143, #402).

use super::*;
use crate::widgets::home_surface::copy::tr;
use crate::widgets::label_fit_test_support::fresh_backend;
use crate::widgets::Widget;
use crate::Rect;
use de_editor_core::{EditorState, Locale};

#[test]
fn every_link_reads_whole_in_every_locale() {
    for locale in Locale::ALL {
        let mut state = EditorState::default();
        state.editor_ui.locale = locale;
        state.editor_ui.home.show(false);
        let home = HomeSurface::for_editor(&state).unwrap();
        for w in [480.0, 640.0, 900.0, 1440.0] {
            let mut backend = fresh_backend();
            home.paint(
                &mut PaintCx {
                    backend: &mut backend,
                },
                Rect::xywh(0.0, 0.0, w, 900.0),
            );
            for key in IMPORT_KEYS {
                let label = tr(locale, key);
                assert!(
                    backend.runs.iter().any(|run| run.text == label),
                    "{locale:?} at {w}: {label}"
                );
            }
        }
    }
}
