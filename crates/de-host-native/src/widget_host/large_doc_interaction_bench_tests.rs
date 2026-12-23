//! Interaction latency on the large document with the full chrome open.
//!
//! Splits every step into the input event and the frame it causes, so a
//! slow step names its phase; each phase prints minimum, median and p95.
//! Measurement, not a gate:
//!
//! `cargo test --release -p de-host-native --features gl-host --lib large_doc_interaction -- --ignored --nocapture --test-threads=1`
//!
//! The document is the session benchmark's (`DE_MEM_PAGES` / `DE_MEM_BOARDS`
//! / `DE_MEM_ROWS`); `DE_BENCH_STEPS` (default 20) sets the repeats.

use super::large_doc_memory_bench_tests::{env_usize, session_host, stats, Painter, H, W};
use super::WidgetHostNative;
use crate::backend::NativeBackend;
use de_editor_core::{EditorCommand, NodeId};
use std::time::Instant;

const VW: f32 = W as f32;
const VH: f32 = H as f32;

fn timed(run: impl FnOnce()) -> f64 {
    let started = Instant::now();
    run();
    started.elapsed().as_secs_f64() * 1e3
}

/// Run `steps` event + frame pairs and print both phases.
fn measure(
    label: &str,
    steps: usize,
    host: &mut WidgetHostNative,
    painter: &mut Painter,
    mut event: impl FnMut(&mut WidgetHostNative, usize),
) {
    let mut events = Vec::with_capacity(steps);
    let mut frames = Vec::with_capacity(steps);
    for step in 0..steps {
        events.push(timed(|| event(host, step)));
        frames.push(painter.paint(host));
    }
    // The minimum is the figure to compare on a machine that does other work.
    let low = |ms: &[f64]| ms.iter().copied().fold(f64::INFINITY, f64::min);
    let (event_min, frame_min) = (low(&events), low(&frames));
    let (event, event95) = stats(events);
    let (frame, frame95) = stats(frames);
    println!(
        "BENCH {label:<22} event {event_min:7.2} {event:7.2} {event95:7.2} ms | frame {frame_min:7.2} {frame:7.2} {frame95:7.2} ms"
    );
}

/// Let a gesture end and its progressive restore finish.
fn settle(host: &mut WidgetHostNative, painter: &mut Painter) {
    painter.now_ms += 2_000;
    for _ in 0..12 {
        painter.paint(host);
    }
}

fn select(host: &mut WidgetHostNative, id: &str) {
    host.editor_state_mut().apply(EditorCommand::SetSelection {
        node_id: NodeId::new(id),
    });
    host.mark_dirty();
}

fn set_view(host: &mut WidgetHostNative, zoom: f32, pan_x: f32, pan_y: f32) {
    let viewport = &mut host.editor_state_mut().viewport;
    (viewport.zoom, viewport.pan_x, viewport.pan_y) = (zoom, pan_x, pan_y);
    host.mark_dirty();
}

/// One committed property write, as a panel field makes it.
fn edit_property(host: &mut WidgetHostNative, id: &str, opacity: f32) {
    let state = host.editor_state_mut();
    state.commit_history();
    let changed = state.apply(EditorCommand::PatchNodeData {
        node_id: NodeId::new(id),
        patch_json: format!(r#"{{"opacity":{opacity}}}"#),
        page_id: None,
    });
    assert!(changed, "the edit lands");
    host.mark_dirty();
}

/// Pan, zoom and hover at the current view.
fn view_steps(view: &str, steps: usize, host: &mut WidgetHostNative, painter: &mut Painter) {
    let (cx, cy) = (VW * 0.5, VH * 0.5);
    measure(
        &format!("{view}: direct repaint"),
        steps,
        host,
        painter,
        |host, _| host.mark_dirty(),
    );
    measure(
        &format!("{view}: pan"),
        steps * 3,
        host,
        painter,
        |host, i| {
            let dx = if (i / 15) % 2 == 0 { -24.0 } else { 24.0 };
            host.apply_pan_gesture(cx, cy, dx, -8.0, VW, VH);
        },
    );
    measure(
        &format!("{view}: zoom after pan"),
        steps,
        host,
        painter,
        |host, i| {
            let dy = if i < steps / 2 { -4.0 } else { 4.0 };
            host.apply_pinch_gesture(cx, cy, dy, VW, VH);
        },
    );
    measure(&format!("{view}: gesture end"), 8, host, painter, |_, _| {});
    settle(host, painter);
    host.drop_pan_cache();
    measure(
        &format!("{view}: zoom, no layer"),
        steps,
        host,
        painter,
        |host, i| {
            let dy = if i < steps / 2 { -4.0 } else { 4.0 };
            host.apply_pinch_gesture(cx, cy, dy, VW, VH);
        },
    );
    settle(host, painter);
    measure(
        &format!("{view}: hover"),
        steps * 2,
        host,
        painter,
        |host, i| {
            host.apply_cursor_move(cx - 200.0 + i as f32 * 11.0, cy - 100.0 + i as f32 * 7.0);
        },
    );
}

#[test]
#[ignore = "benchmark, run by hand"]
fn large_doc_interaction_benchmark() {
    let steps = env_usize("DE_BENCH_STEPS", 20);
    let pages = env_usize("DE_MEM_PAGES", 14);
    let boards = env_usize("DE_MEM_BOARDS", 100);
    let rows = env_usize("DE_MEM_ROWS", 46);
    let mut host = session_host(pages, boards, rows);
    host.editor_state_mut().editor_ui.sidebar_open = true;
    let mut painter = Painter {
        backend: NativeBackend::with_dpi(2.0),
        surface: skia_safe::surfaces::raster_n32_premul((W, H)).expect("surface"),
        now_ms: 1_000,
    };
    println!("BENCH first paint {:.0} ms", painter.paint(&mut host));

    view_steps("50 %", steps, &mut host, &mut painter);
    // The whole page on screen.
    set_view(&mut host, 0.035, 400.0, 20.0);
    view_steps("fit", steps, &mut host, &mut painter);
    set_view(&mut host, 1.0, 320.0, 40.0);
    painter.paint(&mut host);

    let label = |i: usize| format!("p0b0r{}-label", i % rows.max(1));
    measure("click node", steps, &mut host, &mut painter, |host, i| {
        let (x, y) = (420.0, 180.0 + (i % 12) as f32 * 40.0);
        host.apply_press(x, y, VW, VH);
        host.apply_release_with_viewport(VW, VH);
    });
    measure("select by id", steps, &mut host, &mut painter, |host, i| {
        select(host, &label(i));
    });
    measure(
        "layer panel wheel",
        steps,
        &mut host,
        &mut painter,
        |host, i| {
            let dy = if i < steps / 2 { -60.0 } else { 60.0 };
            host.apply_wheel(120.0, VH * 0.6, dy, VW, VH);
        },
    );
    // The first edit after opening has no history to share with.
    measure("first edit", 1, &mut host, &mut painter, |host, _| {
        edit_property(host, &label(1), 0.99);
    });
    measure(
        "property edit",
        steps,
        &mut host,
        &mut painter,
        |host, i| {
            edit_property(host, &label(1), 0.9 - i as f32 * 0.01);
        },
    );
    measure("undo", steps, &mut host, &mut painter, |host, _| {
        assert!(host.apply_undo(), "a step to undo");
    });
    measure("redo", steps, &mut host, &mut painter, |host, _| {
        assert!(host.apply_redo(), "a step to redo");
    });

    // Grab the first board by its top-left corner and drag it.
    select(&mut host, "p0b0");
    painter.paint(&mut host);
    let (x, y) = (330.0, 45.0);
    host.apply_cursor_move(x, y);
    painter.paint(&mut host);
    measure("drag press", 1, &mut host, &mut painter, |host, _| {
        host.apply_press(x, y, VW, VH);
    });
    measure(
        "drag move",
        steps * 2,
        &mut host,
        &mut painter,
        |host, i| {
            host.apply_cursor_move(x + i as f32 * 4.0, y + i as f32 * 3.0);
        },
    );
    measure("drag release", 1, &mut host, &mut painter, |host, _| {
        host.apply_release_with_viewport(VW, VH);
    });
    settle(&mut host, &mut painter);
    measure(
        "page switch",
        pages.saturating_sub(1).max(1),
        &mut host,
        &mut painter,
        |host, i| {
            host.editor_state_mut().set_active_page((i + 1) % pages);
            host.mark_dirty();
        },
    );

    // The same edit once the page has an instance, a variable and a
    // prototype link, which add whole-page passes to every edit.
    host.editor_state_mut().set_active_page(0);
    link_first_page(host.editor_state_mut());
    select(&mut host, &label(1));
    painter.paint(&mut host);
    measure(
        "edit, linked page",
        steps,
        &mut host,
        &mut painter,
        |host, i| {
            edit_property(host, &label(1), 0.8 - i as f32 * 0.01);
        },
    );
}

fn link_first_page(state: &mut de_editor_core::EditorState) {
    let extra = jian_ops_schema::load_str(
        r##"{"version":"1.0.0","children":[
          {"type":"frame","id":"bench-master","name":"Card","reusable":true,
           "x":0,"y":-400,"width":80,"height":30,
           "events":{"onTap":[{"pop":null}]},
           "children":[{"type":"rectangle","id":"bench-dot","width":9,"height":9,
             "fill":[{"type":"solid","color":"$bench-ink"}]}]},
          {"type":"ref","id":"bench-card","ref":"bench-master","x":100,"y":-400}
        ]}"##,
    )
    .expect("fixture JSON parses")
    .value;
    let page = &mut state.doc.pages.as_mut().expect("pages")[0];
    page.children.extend(extra.children);
    state.mark_document_changed();
}
