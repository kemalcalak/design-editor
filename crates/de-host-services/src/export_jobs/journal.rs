//! An export job's record on disk: `<output folder>/.de-export/<id>.jsonl`.
//!
//! One JSON object per line, only ever appended, so a killed process loses
//! at most the line it was writing and the position of an outcome never
//! changes (it is the cursor `get_export_status` pages by). Beside it:
//!
//! - `<id>.lock` is held (an OS file lock) by the process running the job.
//!   The OS drops it with the process, so an unfinished journal nobody locks
//!   was interrupted. The file stays until the export is forgotten: removing
//!   it on release would let one process lock the removed file and another a
//!   new one.
//! - `<id>.manifest.json` appears, whole, once every output is closed.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::ExportJobError;

/// The folder, next to an export's files, that holds its records.
pub const JOB_DIR: &str = ".de-export";
/// How often and how long a start retries a lock that [`JobStore::is_locked`]
/// may be probing.
const LOCK_TRIES: usize = 10;
const LOCK_RETRY: std::time::Duration = std::time::Duration::from_millis(10);
/// Finished exports remembered per output folder.
const KEPT_FINISHED: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    /// One file per top-level frame.
    Frames,
    /// One deck: a file, or HyperFrames' two.
    Deck,
}

/// One file the export has to produce.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedOutput {
    /// The frame's node id; the file name for a deck.
    pub id: String,
    /// A plain name in the folder holding [`JOB_DIR`].
    pub file: String,
}

/// What was asked for. Fixed when the export starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobSpec {
    pub export_id: String,
    pub kind: JobKind,
    pub format: String,
    /// The absolute `outputDir` or `outputPath`.
    pub output: String,
    pub scale: f32,
    pub time_ms: f64,
    pub outputs: Vec<PlannedOutput>,
}

/// The document the files were rendered from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobSource {
    pub document_hash: String,
    pub document_revision: u64,
    pub page_index: usize,
}

/// How one output ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputLine {
    /// Index into [`JobSpec::outputs`].
    pub index: usize,
    /// Size of the closed file; `None` when it failed.
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// The last line of a job that ran to its end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DoneLine {
    /// What the export tool answers.
    pub result: serde_json::Value,
    /// Why the export as a whole failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Line {
    Spec(JobSpec),
    Source(JobSource),
    Output(OutputLine),
    Done(DoneLine),
    /// A later export wrote over these files.
    Superseded {
        by: String,
    },
}

/// A journal read back.
#[derive(Debug, Clone, PartialEq)]
pub struct Journal {
    pub spec: JobSpec,
    pub source: Option<JobSource>,
    /// Outcomes in the order they happened.
    pub log: Vec<OutputLine>,
    pub done: Option<DoneLine>,
    pub superseded: Option<String>,
}

impl Journal {
    /// The latest outcome of each planned output.
    pub fn outcomes(&self) -> Vec<Option<&OutputLine>> {
        let mut latest = vec![None; self.spec.outputs.len()];
        for line in &self.log {
            if let Some(slot) = latest.get_mut(line.index) {
                *slot = Some(line);
            }
        }
        latest
    }

    fn finished(&self) -> bool {
        self.done.is_some() || self.superseded.is_some()
    }
}

/// Where one job's records live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobStore {
    /// The folder the files land in.
    pub base: PathBuf,
    pub export_id: String,
}

/// The run lock. Dropping it (or losing the process) releases it.
#[derive(Debug)]
pub struct JobLock {
    /// `None` on a filesystem without locks.
    _file: Option<File>,
}

impl JobStore {
    pub fn new(base: &Path, export_id: &str) -> Self {
        Self {
            base: base.to_path_buf(),
            export_id: export_id.to_string(),
        }
    }

    fn file(&self, extension: &str) -> PathBuf {
        self.base
            .join(JOB_DIR)
            .join(format!("{}.{extension}", self.export_id))
    }

    pub fn journal_path(&self) -> PathBuf {
        self.file("jsonl")
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.file("manifest.json")
    }

    /// The journal, or `None` when there is none (or its first line never
    /// made it to disk).
    pub fn load(&self) -> Result<Option<Journal>, ExportJobError> {
        let path = self.journal_path();
        let mut text = Vec::new();
        match File::open(&path) {
            Ok(mut file) => file
                .read_to_end(&mut text)
                .map_err(|e| ExportJobError::record(&path, e))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(ExportJobError::record(&path, e)),
        };
        let mut journal: Option<Journal> = None;
        for line in text.split(|byte| *byte == b'\n') {
            // A torn line is what a killed process was writing: skip it.
            let Ok(line) = serde_json::from_slice::<Line>(line) else {
                continue;
            };
            match (line, &mut journal) {
                (Line::Spec(spec), journal @ None) => {
                    *journal = Some(Journal {
                        spec,
                        source: None,
                        log: Vec::new(),
                        done: None,
                        superseded: None,
                    });
                }
                (Line::Source(source), Some(journal)) => journal.source = Some(source),
                (Line::Output(output), Some(journal)) => journal.log.push(output),
                (Line::Done(done), Some(journal)) => journal.done = Some(done),
                (Line::Superseded { by }, Some(journal)) => journal.superseded = Some(by),
                (_, None) | (Line::Spec(_), Some(_)) => {}
            }
        }
        // The names become paths, and the file may have come from anywhere.
        let named = journal.iter().flat_map(|journal| &journal.spec.outputs);
        if let Some(output) = named.into_iter().find(|output| !is_plain(&output.file)) {
            let detail = format!("{:?} is not a file name", output.file);
            return Err(ExportJobError::record(&path, detail));
        }
        Ok(journal)
    }

    /// Start the journal over with `spec` as its only line.
    pub fn create(&self, spec: &JobSpec) -> Result<(), ExportJobError> {
        let path = self.journal_path();
        std::fs::write(&path, b"").map_err(|e| ExportJobError::record(&path, e))?;
        self.append(&Line::Spec(spec.clone()))
    }

    /// Append one line. The leading newline ends a line torn by a killed
    /// process, so it can never swallow this one.
    pub fn append(&self, line: &Line) -> Result<(), ExportJobError> {
        let path = self.journal_path();
        let mut text = vec![b'\n'];
        serde_json::to_writer(&mut text, line).map_err(|e| ExportJobError::record(&path, e))?;
        text.push(b'\n');
        OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut file| file.write_all(&text))
            .map_err(|e| ExportJobError::record(&path, e))
    }

    /// Take the run lock; `None` while another holder has it.
    pub fn lock(&self) -> Result<Option<JobLock>, ExportJobError> {
        let path = self.file("lock");
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|e| ExportJobError::record(&path, e))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(JobLock { _file: Some(file) })),
            Err(TryLockError::WouldBlock) => Ok(None),
            // A filesystem without locks: run, unguarded across processes.
            Err(TryLockError::Error(_)) => Ok(Some(JobLock { _file: None })),
        }
    }

    /// [`Self::lock`], not mistaking another process's [`Self::is_locked`]
    /// probe, which holds the file for an instant, for a running job.
    pub fn lock_past_probes(&self) -> Result<Option<JobLock>, ExportJobError> {
        for _ in 1..LOCK_TRIES {
            if let Some(lock) = self.lock()? {
                return Ok(Some(lock));
            }
            std::thread::sleep(LOCK_RETRY);
        }
        self.lock()
    }

    /// Whether some process is running this job.
    pub fn is_locked(&self) -> bool {
        // Shared, so two probes never take each other for a running job.
        File::open(self.file("lock"))
            .is_ok_and(|file| matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)))
    }

    /// Whether `line`'s file is still there as it was closed.
    pub fn landed(&self, spec: &JobSpec, line: &OutputLine) -> bool {
        let Some(output) = spec.outputs.get(line.index) else {
            return false;
        };
        line.bytes.is_some_and(|bytes| {
            std::fs::metadata(self.base.join(&output.file))
                .is_ok_and(|meta| meta.is_file() && meta.len() == bytes)
        })
    }

    /// Put the manifest in place in one step.
    pub fn write_manifest(&self, manifest: &serde_json::Value) -> Result<(), ExportJobError> {
        let path = self.manifest_path();
        let fail = |e: &dyn std::fmt::Display| ExportJobError::record(&path, e);
        let (temp, mut file) =
            crate::doc_io::atomic_file::create_sibling_temp(&path).map_err(|e| fail(&e))?;
        let written = serde_json::to_vec_pretty(manifest)
            .map_err(std::io::Error::from)
            .and_then(|bytes| file.write_all(&bytes))
            .and_then(|()| file.sync_all());
        drop(file);
        let placed = written.map_err(|e| fail(&e)).and_then(|()| {
            crate::doc_io::atomic_file::replace_file(&temp, &path).map_err(|e| fail(&e))
        });
        if placed.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        placed
    }

    pub fn remove_manifest(&self) -> Result<(), ExportJobError> {
        let path = self.manifest_path();
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(ExportJobError::record(&path, e))
            }
            _ => Ok(()),
        }
    }

    /// The jobs recorded in `base`, newest first.
    pub fn in_folder(base: &Path) -> Vec<JobStore> {
        let mut found: Vec<(std::time::SystemTime, JobStore)> =
            std::fs::read_dir(base.join(JOB_DIR))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| {
                    let name = entry.file_name();
                    let id = name.to_str()?.strip_suffix(".jsonl")?;
                    let modified = entry.metadata().and_then(|meta| meta.modified()).ok()?;
                    Some((modified, JobStore::new(base, id)))
                })
                .collect();
        found.sort_by(|a, b| b.0.cmp(&a.0));
        found.into_iter().map(|(_, store)| store).collect()
    }

    /// Before writing `spec`'s files: earlier exports of any of them stop
    /// counting as complete. Fails while another process is still writing
    /// them; `ours` names the jobs queued in this one.
    pub fn supersede_others(
        &self,
        spec: &JobSpec,
        ours: impl Fn(&str) -> bool,
    ) -> Result<(), ExportJobError> {
        // macOS and Windows folders usually ignore case.
        let files: std::collections::HashSet<String> = spec
            .outputs
            .iter()
            .map(|output| output.file.to_lowercase())
            .collect();
        for other in Self::in_folder(&self.base) {
            if other.export_id == self.export_id || ours(&other.export_id) {
                continue;
            }
            let Ok(Some(journal)) = other.load() else {
                continue;
            };
            let overlaps = journal
                .spec
                .outputs
                .iter()
                .any(|output| files.contains(&output.file.to_lowercase()));
            if journal.superseded.is_some() || !overlaps {
                continue;
            }
            if journal.done.is_none() && other.is_locked() {
                return Err(ExportJobError::OutputBusy {
                    by: other.export_id,
                });
            }
            // The manifest goes first: it is what calls the files complete.
            other.remove_manifest()?;
            other.append(&Line::Superseded {
                by: self.export_id.clone(),
            })?;
        }
        Ok(())
    }

    /// Forget the oldest finished exports of this folder.
    pub fn prune(&self) {
        let finished = Self::in_folder(&self.base)
            .into_iter()
            .filter(|store| matches!(store.load(), Ok(Some(journal)) if journal.finished()));
        for old in finished.skip(KEPT_FINISHED) {
            // Held while its files go, so nobody runs what is being removed.
            let Ok(Some(lock)) = old.lock() else {
                continue;
            };
            let _ = old.remove_manifest();
            let _ = std::fs::remove_file(old.journal_path());
            drop(lock);
            let _ = std::fs::remove_file(old.file("lock"));
        }
    }
}

/// One ordinary path component: no folder, no `..`, no drive.
fn is_plain(file: &str) -> bool {
    use std::path::Component;
    let mut components = Path::new(file).components();
    matches!(components.next(), Some(Component::Normal(name)) if name == file)
        && components.next().is_none()
}
