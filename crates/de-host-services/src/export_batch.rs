//! Batch frame export — the render + IO loop behind File ▸ "Export all
//! frames".
//!
//! This is a loop wrapped around the EXISTING single-frame exporter, not
//! a second renderer: the scene is built by the same
//! `de_pen_loader::editor_state_to_active_page_layout_scene` the File ▸
//! Export image path uses, and each frame goes through the painter
//! and encoder of [`crate::export::export_node_raster`]. Exporting a deck
//! therefore produces byte-identical images to selecting each frame and
//! exporting it by hand — only the file naming, the loop and the encoding
//! threads live here.
//!
//! Which frames get exported (and under which names) is decided
//! upstream by `de_editor_core::export_batch`; this module only renders
//! what it is handed and aggregates the outcome, so one bad frame never
//! aborts the rest of the run.

use de_editor_core::export_batch::FrameExportTarget;
use de_editor_core::EditorState;

use crate::export::{paint_node_pixels, ExportError, RasterFormat, RasterPixels};
use std::path::{Path, PathBuf};

/// File ▸ "Export all frames" always writes PNG. The export dialog's format
/// applies to the single-frame path only — a deck of screenshots wants lossless
/// alpha, and PDF/SVG have page-level (not per-frame) semantics here.
pub const BATCH_EXTENSION: &str = "png";

/// Outcome of one batch run: which files landed and which frames
/// failed, so the host can report both in a single dialog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchExportReport {
    /// File names written, in export order.
    pub written: Vec<String>,
    /// `(file name, error detail)` for frames that failed to render.
    pub failed: Vec<(String, String)>,
}

impl BatchExportReport {
    /// Frames attempted (written + failed).
    pub fn attempted(&self) -> usize {
        self.written.len() + self.failed.len()
    }

    /// True when every attempted frame was written.
    pub fn all_written(&self) -> bool {
        self.failed.is_empty()
    }
}

/// Render each planned frame into `directory` at the editor's current
/// export scale. Never short-circuits: a frame that fails is recorded
/// and the loop moves on to the next one.
pub fn export_frames_to_dir(
    state: &EditorState,
    directory: &Path,
    targets: &[FrameExportTarget],
) -> BatchExportReport {
    if targets.is_empty() {
        return BatchExportReport::default();
    }
    let scale = state.editor_ui.export_scale;
    let results =
        FrameBatch::raster(state, RasterFormat::Png).write(directory, targets, scale, &|_, _| {});
    collect_report(targets, results).0
}

/// What one written frame left behind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrameFile {
    pub bytes: u64,
    /// What the file leaves out (SVG only).
    pub warnings: Vec<String>,
}

/// Told about each frame once its file is closed, or failed: the target's
/// index and the outcome. Called from the encoding threads, in finish order.
pub type FrameLanded<'a> = &'a (dyn Fn(usize, &Result<FrameFile, ExportError>) + Sync);

/// A page laid out for a batch, detached from the document it came from:
/// one scene for the whole batch, because the layout pass is identical for
/// every frame on the page.
pub struct FrameBatch {
    scene: de_editor_ui::layout_scene::LayoutScene,
    format: BatchFormat,
}

/// What the files of a batch contain.
enum BatchFormat {
    Raster(RasterFormat),
    /// With the layer names its ids are made of.
    Svg(de_pen_loader::SceneLayerNames),
}

impl FrameBatch {
    /// Lay out the active page for files of `extension`; `None` when no
    /// frame exporter writes that format.
    pub fn new(state: &EditorState, extension: &str) -> Option<Self> {
        if extension == "svg" {
            return Some(Self::svg(state));
        }
        RasterFormat::from_extension(extension).map(|format| Self::raster(state, format))
    }

    fn raster(state: &EditorState, format: RasterFormat) -> Self {
        Self {
            scene: de_pen_loader::editor_state_to_active_page_layout_scene(state),
            format: BatchFormat::Raster(format),
        }
    }

    fn svg(state: &EditorState) -> Self {
        let (scene, names) =
            de_pen_loader::editor_state_to_active_page_layout_scene_with_names(state);
        Self {
            scene,
            format: BatchFormat::Svg(names),
        }
    }

    /// Write `targets` into `directory`, one result per target, in order.
    pub fn write(
        &self,
        directory: &Path,
        targets: &[FrameExportTarget],
        scale: f32,
        landed: FrameLanded,
    ) -> Vec<Result<FrameFile, ExportError>> {
        if targets.is_empty() {
            return Vec::new();
        }
        let names = match &self.format {
            BatchFormat::Raster(format) => {
                return write_frames(
                    &self.scene,
                    (*format, scale),
                    directory,
                    targets,
                    MAX_HANDED_OVER_BYTES,
                    landed,
                );
            }
            BatchFormat::Svg(names) => names,
        };
        let mut results = Vec::with_capacity(targets.len());
        for (index, target) in targets.iter().enumerate() {
            let result = crate::export_svg::render_layered_node_svg(
                &self.scene,
                names,
                target.node_id.as_str(),
            )
            .map_err(|e| ExportError::SvgSerialize(e.to_string()))
            .and_then(|export| {
                let bytes = export.svg.len() as u64;
                std::fs::write(directory.join(&target.file_name), export.svg)
                    .map_err(|e| ExportError::Write(e.to_string()))?;
                Ok(FrameFile {
                    bytes,
                    warnings: export.warnings,
                })
            });
            landed(index, &result);
            results.push(result);
        }
        results
    }
}

/// The batch's report and every file's warnings, prefixed with its name.
fn collect_report(
    targets: &[FrameExportTarget],
    results: Vec<Result<FrameFile, ExportError>>,
) -> (BatchExportReport, Vec<String>) {
    let mut report = BatchExportReport::default();
    let mut warnings = Vec::new();
    for (target, result) in targets.iter().zip(results) {
        match result {
            Ok(file) => {
                report.written.push(target.file_name.clone());
                warnings.extend(
                    file.warnings
                        .into_iter()
                        .map(|w| format!("{}: {w}", target.file_name)),
                );
            }
            Err(e) => report
                .failed
                .push((target.file_name.clone(), e.to_string())),
        }
    }
    (report, warnings)
}

/// Threads that encode and write while the caller paints the next frame.
const ENCODE_WORKERS: usize = 6;

/// A frame with more pixel memory than this is encoded where it was
/// painted, so a batch of huge frames never holds several at once.
const MAX_HANDED_OVER_BYTES: usize = 64 * 1024 * 1024;

/// Paint every target in order on this thread (painting uses its image and
/// font caches), and encode and write the files on worker threads: the
/// compression is most of an export. A frame of more than `max_handed_over`
/// bytes is encoded here. One result per target, in order.
fn write_frames(
    scene: &de_editor_ui::layout_scene::LayoutScene,
    (format, scale): (RasterFormat, f32),
    directory: &Path,
    targets: &[FrameExportTarget],
    max_handed_over: usize,
    landed: FrameLanded,
) -> Vec<Result<FrameFile, ExportError>> {
    let write_file = |target: &FrameExportTarget, pixels: &RasterPixels| {
        let path: PathBuf = directory.join(&target.file_name);
        let encoded = pixels.encode()?;
        let bytes = encoded.len() as u64;
        std::fs::write(path, encoded).map_err(|e| ExportError::Write(e.to_string()))?;
        Ok(FrameFile {
            bytes,
            warnings: Vec::new(),
        })
    };
    let write = |index: usize, pixels: &RasterPixels| {
        let result = write_file(&targets[index], pixels);
        landed(index, &result);
        result
    };
    let paint = |index: usize| {
        let id = targets[index].node_id.as_str();
        let painted = paint_node_pixels(scene, id, format, scale);
        if let Err(error) = &painted {
            landed(index, &Err(error.clone()));
        }
        painted
    };
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
    let workers = ENCODE_WORKERS
        .min(cores.saturating_sub(1))
        .min(targets.len() - 1);
    let mut results: Vec<Result<FrameFile, ExportError>> = Vec::with_capacity(targets.len());
    if workers == 0 {
        results.extend((0..targets.len()).map(|index| write(index, &paint(index)?)));
        return results;
    }
    // No queue: a painted frame waits until a worker is free, which bounds
    // the pixels in memory.
    let (sender, receiver) = std::sync::mpsc::sync_channel::<(usize, RasterPixels)>(0);
    // Owned by the workers alone, so a send cannot wait for threads that
    // are gone.
    let receiver = std::sync::Arc::new(std::sync::Mutex::new(receiver));
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let receiver = std::sync::Arc::clone(&receiver);
                let write = &write;
                scope.spawn(move || {
                    let mut done = Vec::new();
                    loop {
                        let next = receiver
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .recv();
                        let Ok((index, pixels)) = next else {
                            return done;
                        };
                        done.push((index, write(index, &pixels)));
                    }
                })
            })
            .collect();
        drop(receiver);
        for index in 0..targets.len() {
            results.push(paint(index).and_then(|pixels| {
                if pixels.byte_len() > max_handed_over {
                    return write(index, &pixels);
                }
                // The workers only stop once the sender is gone.
                match sender.send((index, pixels)) {
                    // Replaced by the worker's result once it is done.
                    Ok(()) => Ok(FrameFile::default()),
                    Err(std::sync::mpsc::SendError((_, pixels))) => write(index, &pixels),
                }
            }));
        }
        drop(sender);
        for handle in handles {
            match handle.join() {
                Ok(done) => {
                    for (index, result) in done {
                        results[index] = result;
                    }
                }
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
    });
    results
}

/// Write each planned frame as one layered SVG (#407): the layer tree as
/// nested groups, layer names as ids, live text, embedded images. Returns
/// the report and every file's left-out features, prefixed with its name.
pub fn export_frames_svg_to_dir(
    state: &EditorState,
    directory: &Path,
    targets: &[FrameExportTarget],
) -> (BatchExportReport, Vec<String>) {
    if targets.is_empty() {
        return (BatchExportReport::default(), Vec::new());
    }
    let results = FrameBatch::svg(state).write(directory, targets, 1.0, &|_, _| {});
    collect_report(targets, results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use de_editor_core::export_batch::plan_frame_exports;
    use de_editor_core::node_id::NodeId;

    fn temp_dir(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        p.push(format!(
            "design-editor-batch-export-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&p).expect("temp dir");
        p
    }

    fn deck_state() -> EditorState {
        let doc = jian_ops_schema::load_str(
            r##"{"version":"1.0.0","children":[
                {"type":"frame","id":"f1","name":"封面","x":0,"y":0,"width":40,"height":40,
                 "fill":[{"type":"solid","color":"#ff0000"}]},
                {"type":"frame","id":"f2","name":"步骤 1","x":100,"y":0,"width":40,"height":40,
                 "fill":[{"type":"solid","color":"#00ff00"}]}
            ]}"##,
        )
        .expect("fixture JSON parses")
        .value;
        EditorState::from_document(doc)
    }

    #[test]
    fn every_planned_frame_lands_as_its_own_file() {
        let state = deck_state();
        let dir = temp_dir("all-frames");
        let targets = plan_frame_exports(&state, BATCH_EXTENSION);

        let report = export_frames_to_dir(&state, &dir, &targets);

        assert!(report.all_written(), "unexpected failures: {report:?}");
        assert_eq!(report.written, vec!["01-封面.png", "02-步骤 1.png"]);
        for name in &report.written {
            let bytes = std::fs::read(dir.join(name)).expect("export file exists");
            assert!(bytes.starts_with(b"\x89PNG"), "{name} is not a PNG");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failing_frame_is_reported_without_stopping_the_batch() {
        let state = deck_state();
        let dir = temp_dir("partial-failure");
        let mut targets = plan_frame_exports(&state, BATCH_EXTENSION);
        // Splice a target the scene cannot resolve between two good
        // ones — the run must still write both neighbours.
        targets.insert(
            1,
            FrameExportTarget {
                node_id: NodeId::new("does-not-exist"),
                file_name: "02-ghost.png".to_string(),
            },
        );

        let report = export_frames_to_dir(&state, &dir, &targets);

        assert_eq!(report.attempted(), 3);
        assert_eq!(report.written.len(), 2);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].0, "02-ghost.png");
        assert!(!report.all_written());
        assert!(!dir.join("02-ghost.png").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Encoding on worker threads must not change a byte or the order.
    #[test]
    fn a_batch_writes_the_same_files_as_single_exports() {
        let frames: Vec<String> = (0..9)
            .map(|i| {
                format!(
                    r##"{{"type":"frame","id":"f{i}","name":"Frame {i}","x":{x},"y":0,
                     "width":{w},"height":90,"cornerRadius":7,
                     "fill":[{{"type":"solid","color":"#3366{i}{i}80"}}],
                     "children":[{{"type":"text","id":"t{i}","content":"Label {i}","fontSize":18}}]}}"##,
                    x = i * 300,
                    w = 60 + i * 13,
                )
            })
            .collect();
        let json = format!(r#"{{"version":"1.0.0","children":[{}]}}"#, frames.join(","));
        let doc = jian_ops_schema::load_str(&json).expect("fixture").value;
        let mut state = EditorState::from_document(doc);
        state.editor_ui.export_scale = 2.0;
        let dir = temp_dir("same-bytes");
        let targets = plan_frame_exports(&state, BATCH_EXTENSION);
        assert_eq!(targets.len(), 9);

        let report = export_frames_to_dir(&state, &dir, &targets);

        let names: Vec<String> = targets.iter().map(|t| t.file_name.clone()).collect();
        assert_eq!(report.written, names);
        let scene = de_pen_loader::editor_state_to_active_page_layout_scene(&state);
        for target in &targets {
            let single = dir.join("single.png");
            crate::export::export_node_raster(
                &scene,
                target.node_id.as_str(),
                &single,
                RasterFormat::Png,
                2.0,
            )
            .expect("single export");
            assert!(
                std::fs::read(dir.join(&target.file_name)).expect("batch file")
                    == std::fs::read(&single).expect("single file"),
                "{} differs",
                target.file_name
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A frame over the hand-over limit is encoded on the painting thread,
    /// next to ones that go to a worker.
    #[test]
    fn a_frame_over_the_hand_over_limit_is_written_the_same() {
        let doc = jian_ops_schema::load_str(
            r##"{"version":"1.0.0","children":[
                {"type":"frame","id":"big","name":"Big","x":0,"y":0,"width":90,"height":70,
                 "fill":[{"type":"solid","color":"#336699"}]},
                {"type":"frame","id":"a","name":"A","x":200,"y":0,"width":40,"height":40,
                 "fill":[{"type":"solid","color":"#00ff00"}]},
                {"type":"frame","id":"b","name":"B","x":300,"y":0,"width":40,"height":40,
                 "fill":[{"type":"solid","color":"#ff0000"}]}
            ]}"##,
        )
        .expect("fixture JSON parses")
        .value;
        let state = EditorState::from_document(doc);
        let scene = de_pen_loader::editor_state_to_active_page_layout_scene(&state);
        let bytes = |id: &str| {
            paint_node_pixels(&scene, id, RasterFormat::Png, 1.0)
                .expect("paints")
                .byte_len()
        };
        assert_eq!(bytes("a"), 40 * 40 * 4);
        let limit = bytes("a");
        assert!(bytes("big") > limit);
        let dir = temp_dir("over-limit");
        let targets = plan_frame_exports(&state, BATCH_EXTENSION);

        let results = write_frames(
            &scene,
            (RasterFormat::Png, 1.0),
            &dir,
            &targets,
            limit,
            &|_, _| {},
        );

        assert_eq!(results.len(), 3);
        for (target, result) in targets.iter().zip(results) {
            result.expect("written");
            let id = target.node_id.as_str();
            let single =
                crate::export::render_node_raster_bytes(&scene, id, RasterFormat::Png, 1.0)
                    .expect("single export");
            let written = std::fs::read(dir.join(&target.file_name)).expect("batch file");
            assert!(written == single, "{id} differs");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The left half of the frame paints nothing: JPEG has no alpha, so it
    /// must come out on the single export's white, not black.
    #[test]
    fn a_transparent_area_is_white_in_a_jpeg() {
        let doc = jian_ops_schema::load_str(
            r##"{"version":"1.0.0","children":[
                {"type":"frame","id":"f","name":"F","x":0,"y":0,"width":80,"height":40,
                 "children":[{"type":"rectangle","id":"r","x":40,"y":0,"width":40,"height":40,
                  "fill":[{"type":"solid","color":"#ff0000"}]},
                 {"type":"rectangle","id":"l","x":0,"y":0,"width":4,"height":4,
                  "fill":[{"type":"solid","color":"#ff0000"}]}]}
            ]}"##,
        )
        .expect("fixture JSON parses")
        .value;
        let state = EditorState::from_document(doc);
        let dir = temp_dir("jpeg-background");
        let targets = plan_frame_exports(&state, "jpeg");

        let batch = FrameBatch::new(&state, "jpeg").expect("known format");
        for result in batch.write(&dir, &targets, 1.0, &|_, _| {}) {
            result.expect("written");
        }

        let file = std::fs::read(dir.join(&targets[0].file_name)).expect("batch file");
        assert!(file.starts_with(&[0xFF, 0xD8, 0xFF]), "not a JPEG");
        let image = skia_safe::Image::from_encoded(skia_safe::Data::new_copy(&file))
            .expect("decodes")
            .make_raster_image(None, None)
            .expect("raster");
        let pixels = image.peek_pixels().expect("pixels");
        assert_eq!((image.width(), image.height()), (80, 40));
        let empty = pixels.get_color((20, 24));
        assert!(
            empty.r() > 250 && empty.g() > 250 && empty.b() > 250,
            "{empty:?}"
        );
        let filled = pixels.get_color((64, 24));
        assert!(filled.r() > 200 && filled.g() < 60, "{filled:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unknown_format_is_refused() {
        assert!(FrameBatch::new(&deck_state(), "gif").is_none());
    }

    #[test]
    fn an_empty_plan_writes_nothing() {
        let state = deck_state();
        let dir = temp_dir("empty-plan");
        let report = export_frames_to_dir(&state, &dir, &[]);
        assert_eq!(report.attempted(), 0);
        assert!(report.all_written());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
