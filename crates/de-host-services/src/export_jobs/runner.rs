//! Running one export job on the worker thread.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use de_editor_core::export_batch::FrameExportTarget;
use de_editor_core::shared_state::SharedState;
use de_editor_core::{EditorState, NodeId};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};

use super::journal::{
    DoneLine, JobKind, JobLock, JobSource, JobSpec, JobStore, Journal, Line, OutputLine,
};
use super::{ExportJobError, ExportJobs};
use crate::export_batch::FrameBatch;

pub(super) struct Work {
    pub jobs: Arc<ExportJobs>,
    pub store: JobStore,
    pub spec: JobSpec,
    /// The output as the caller wrote it, which the result echoes.
    pub given_output: PathBuf,
    /// The journal already names its source and maybe some outputs.
    pub resumed: bool,
    pub state: SharedState,
    pub lock: JobLock,
}

impl Work {
    pub(super) fn run(self) {
        let Self {
            jobs,
            store,
            spec,
            given_output,
            resumed,
            state,
            lock,
        } = self;
        let run = std::panic::AssertUnwindSafe(|| {
            execute(&jobs, &store, &spec, given_output, resumed, state)
        });
        let ended = match std::panic::catch_unwind(run) {
            Ok(ended) => ended,
            Err(_) => fail(&store, "the export crashed".to_string()),
        };
        // Without its last line the journal reads as interrupted, which is
        // what it is: the same id can finish it later. The reason is kept
        // for whoever asks.
        let stopped = ended.err().map(|error| error.to_string());
        if let Some(reason) = &stopped {
            eprintln!("design-editor export {}: {reason}", store.export_id);
        }
        drop(lock);
        store.prune();
        jobs.finished(&store.export_id, stopped);
    }
}

fn execute(
    jobs: &ExportJobs,
    store: &JobStore,
    spec: &JobSpec,
    given_output: PathBuf,
    resumed: bool,
    state: SharedState,
) -> Result<(), ExportJobError> {
    let queued_here = |id: &str| jobs.lock().is_running(id);
    store.supersede_others(spec, queued_here)?;
    // One left by a run cut short just before its end: it must not vouch for
    // files this run may write again.
    store.remove_manifest()?;
    if !resumed {
        store.append(&Line::Source(source_of(&state)))?;
    }
    let landed = |index: usize| {
        #[cfg(test)]
        if let Some(gate) = &jobs.gate {
            gate(index);
        }
        let _ = index;
    };
    let result = match spec.kind {
        JobKind::Frames => {
            write_frames(store, spec, state, &landed)?;
            frames_result(store, spec, &given_output)?
        }
        JobKind::Deck => match write_deck(store, spec, &given_output, state, &landed)? {
            Ok(result) => result,
            Err(message) => return fail(store, message),
        },
    };
    let journal = reload(store)?;
    // Read back from the disk, not from what the loop thinks it wrote.
    let complete = journal
        .outcomes()
        .iter()
        .all(|line| line.is_some_and(|line| store.landed(spec, line)));
    if complete {
        store.write_manifest(&manifest(&journal))?;
    }
    store.append(&Line::Done(DoneLine {
        result,
        error: None,
    }))
}

fn fail(store: &JobStore, message: String) -> Result<(), ExportJobError> {
    store.append(&Line::Done(DoneLine {
        result: Value::Null,
        error: Some(message),
    }))
}

fn reload(store: &JobStore) -> Result<Journal, ExportJobError> {
    store
        .load()?
        .ok_or_else(|| ExportJobError::record(&store.journal_path(), "the record is gone"))
}

/// Render the frames that have not landed yet, recording each as it does.
fn write_frames(
    store: &JobStore,
    spec: &JobSpec,
    state: SharedState,
    landed: &(dyn Fn(usize) + Sync),
) -> Result<(), ExportJobError> {
    let journal = reload(store)?;
    let pending: Vec<usize> = journal
        .outcomes()
        .iter()
        .enumerate()
        // A frame that failed was tried; one whose file is gone was not kept.
        .filter(|(_, line)| {
            !line.is_some_and(|line| line.error.is_some() || store.landed(spec, line))
        })
        .map(|(index, _)| index)
        .collect();
    let targets: Vec<FrameExportTarget> = pending
        .iter()
        .map(|index| FrameExportTarget {
            node_id: NodeId::new(spec.outputs[*index].id.as_str()),
            file_name: spec.outputs[*index].file.clone(),
        })
        .collect();
    if targets.is_empty() {
        return Ok(());
    }
    let batch = FrameBatch::new(&state, &spec.format).ok_or_else(|| {
        ExportJobError::record(
            &store.journal_path(),
            format!("unknown frame format {:?}", spec.format),
        )
    })?;
    // The layout is all the painter needs: let go of the document.
    drop(state);
    let unrecorded: Mutex<Option<ExportJobError>> = Mutex::new(None);
    crate::export::with_capture_time_ms(spec.time_ms, || {
        batch.write(&store.base, &targets, spec.scale, &|target, result| {
            let index = pending[target];
            landed(index);
            let line = match result {
                Ok(file) => OutputLine {
                    index,
                    bytes: Some(file.bytes),
                    error: None,
                    warnings: file.warnings.clone(),
                },
                Err(error) => OutputLine {
                    index,
                    bytes: None,
                    error: Some(error.to_string()),
                    warnings: Vec::new(),
                },
            };
            if let Err(error) = store.append(&Line::Output(line)) {
                *unrecorded
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(error);
            }
        })
    });
    match unrecorded
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
    {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// What `export_frames` has always answered, from the journal.
fn frames_result(
    store: &JobStore,
    spec: &JobSpec,
    given_output: &std::path::Path,
) -> Result<Value, ExportJobError> {
    let journal = reload(store)?;
    let mut written = Vec::new();
    let mut failed = Vec::new();
    let mut warnings = Vec::new();
    for (output, line) in spec.outputs.iter().zip(journal.outcomes()) {
        let Some(line) = line else { continue };
        match &line.error {
            Some(error) => failed.push(json!({ "file": output.file, "error": error })),
            None => written.push(output.file.clone()),
        }
        warnings.extend(
            line.warnings
                .iter()
                .map(|w| format!("{}: {w}", output.file)),
        );
    }
    let mut result = json!({
        "directory": de_util::display_path::display_path(given_output),
        "format": spec.format,
        "attempted": written.len() + failed.len(),
        "written": written,
        // Partial success is reported, not raised: one unrenderable frame
        // must not throw away the files that did land.
        "failed": failed,
    });
    if spec.format == "svg" {
        result["warnings"] = json!(warnings);
    }
    Ok(result)
}

/// Write the deck; the inner `Err` is the exporter's own message.
fn write_deck(
    store: &JobStore,
    spec: &JobSpec,
    given_output: &std::path::Path,
    state: SharedState,
    landed: &(dyn Fn(usize) + Sync),
) -> Result<Result<Value, String>, ExportJobError> {
    let written = crate::export_deck::write_deck(&state, &spec.format, given_output);
    drop(state);
    for (index, output) in spec.outputs.iter().enumerate() {
        landed(index);
        let line = match &written {
            Ok(_) => match std::fs::metadata(store.base.join(&output.file)) {
                Ok(meta) => (Some(meta.len()), None),
                Err(error) => (None, Some(error.to_string())),
            },
            Err(error) => (None, Some(error.to_string())),
        };
        store.append(&Line::Output(OutputLine {
            index,
            bytes: line.0,
            error: line.1,
            warnings: Vec::new(),
        }))?;
    }
    Ok(written.map_err(|error| error.to_string()))
}

fn manifest(journal: &Journal) -> Value {
    let spec = &journal.spec;
    let files: Vec<Value> = spec
        .outputs
        .iter()
        .zip(journal.outcomes())
        .map(|(output, line)| {
            json!({
                "id": output.id,
                "file": output.file,
                "bytes": line.and_then(|line| line.bytes),
            })
        })
        .collect();
    json!({
        "version": 1,
        "exportId": spec.export_id,
        "state": "complete",
        "kind": spec.kind,
        "format": spec.format,
        "output": spec.output,
        "source": journal.source,
        "files": files,
    })
}

/// Which document an export renders: a hash of everything it is drawn from,
/// so a restarted server can tell the same document from another one (its
/// revision starts over at 0).
pub(super) fn source_of(state: &EditorState) -> JobSource {
    struct Hashing(Sha256);
    impl std::io::Write for Hashing {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    // Buffered: the serializer writes a few bytes at a time.
    let mut hashing = std::io::BufWriter::with_capacity(64 * 1024, Hashing(Sha256::new()));
    let hashed = serde_json::to_writer(&mut hashing, &state.doc)
        .and_then(|()| serde_json::to_writer(&mut hashing, &state.ui.variables.active_theme));
    let document_hash = match (hashed, hashing.into_inner()) {
        (Ok(()), Ok(Hashing(hash))) => {
            let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
            format!("sha256:{hex}")
        }
        _ => super::status::UNKNOWN_HASH.to_string(),
    };
    JobSource {
        document_hash,
        document_revision: state.document_revision(),
        page_index: state.ui.active_page_index,
    }
}
