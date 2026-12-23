//! Open, save and batch-export times on the large document.
//!
//! Measurement, not a gate: run by hand in a release build and compare the
//! printed numbers before and after a change.
//!
//! `cargo test --release -p de-host-services --test large_document_io -- --ignored --nocapture --test-threads=1`
//!
//! `DE_MEM_PAGES` / `DE_MEM_BOARDS` / `DE_MEM_ROWS` resize the document,
//! `DE_BENCH_FRAMES` (default 24) the number of exported boards.

// The memory benchmark uses the rest.
#[allow(dead_code)]
mod support;

use de_editor_core::export_batch::plan_frame_exports;
use de_editor_core::Locale;
use de_host_services::doc_io;
use std::time::Instant;
use support::large_doc::{env_usize, Fixture};

fn timed<T>(label: &str, run: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let value = run();
    println!(
        "BENCH {label:<28} {:8.1} ms",
        started.elapsed().as_secs_f64() * 1e3
    );
    value
}

#[test]
#[ignore = "benchmark, run by hand"]
fn large_document_io_benchmark() {
    let fixture = Fixture::from_env();
    let dir = std::env::temp_dir().join(format!("de-large-io-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("large.de");
    std::fs::write(&path, fixture.json()).expect("fixture file");
    println!(
        "BENCH document: {} nodes, {:.0} MB",
        fixture.node_count(),
        std::fs::metadata(&path).expect("size").len() as f64 / 1e6
    );
    for _ in 0..3 {
        let mut state = timed("open", || {
            doc_io::load_editor_state(&path, Locale::EnUs).expect("opens")
        });
        let _scene = timed("first page layout", || {
            de_pen_loader::editor_state_to_active_page_layout_scene(&state)
        });
        let snapshot = timed("save: capture, no history", || {
            doc_io::CanonicalSaveSnapshot::capture(&state)
        });
        timed("save: capture, reusing", || {
            doc_io::CanonicalSaveSnapshot::capture_reusing(&state, Some(&snapshot))
        });
        timed("save: write (worker)", || {
            doc_io::save_snapshot_to_path(&snapshot, &dir.join("copy.de")).expect("saves")
        });
        state.editor_ui.export_scale = 1.0;
        let mut targets = plan_frame_exports(&state, "png");
        targets.truncate(env_usize("DE_BENCH_FRAMES", 24));
        let report = timed(&format!("export {} frames @1x", targets.len()), || {
            de_host_services::export_batch::export_frames_to_dir(&state, &dir, &targets)
        });
        assert!(report.all_written(), "{report:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
