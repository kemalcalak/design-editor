//! Export jobs (#280): the MCP tools that write files (`export_frames`,
//! `export_deck`) run as jobs with a stable `exportId`, so a client that
//! stopped waiting can ask what became of its export instead of guessing.
//!
//! A job runs on one worker thread per process, one at a time, on a shared
//! copy of the document, and records what it did in an append-only journal
//! next to its files ([`journal`]). The journal is the only source of
//! truth: [`ExportJobs::status`] reads it whether the job runs here, in
//! another process, or was cut short by a restart.
//!
//! Starting an id twice never writes anything twice. While it runs, the
//! second call joins it; once it ended, the call gets the recorded result;
//! after a restart it finishes only the outputs that never landed, and only
//! from the same document.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use de_editor_core::shared_state::SharedState;

mod error;
pub mod journal;
mod runner;
mod status;

pub use error::ExportJobError;
pub use status::{ExportState, ExportStatus};

use journal::{JobKind, JobSpec, JobStore, PlannedOutput};
use runner::Work;

/// Exports running or waiting at once in one process.
const MAX_WAITING: usize = 16;
/// Jobs whose folder this process remembers.
const MAX_KNOWN: usize = 256;
/// How often a waiter looks at a job another process runs.
const FOREIGN_POLL: Duration = Duration::from_millis(250);

/// One export to start, or to join by its id.
pub struct ExportRequest {
    /// The caller's id; `None` for a fresh one.
    pub export_id: Option<String>,
    pub kind: JobKind,
    /// The format, already validated for `kind`.
    pub format: String,
    /// `outputDir` or `outputPath` as the caller wrote it.
    pub output: PathBuf,
    pub scale: f32,
    pub time_ms: f64,
    pub outputs: Vec<PlannedOutput>,
}

impl ExportRequest {
    /// The folder the files land in.
    fn base(&self, output: &Path) -> PathBuf {
        if self.is_folder() {
            output.to_path_buf()
        } else {
            parent_of(output)
        }
    }

    /// Whether `output` is the folder itself rather than a file in one.
    fn is_folder(&self) -> bool {
        self.kind == JobKind::Frames || self.format == "hyperframes"
    }
}

fn parent_of(path: &Path) -> PathBuf {
    path.parent().unwrap_or(path).to_path_buf()
}

/// Which export a status call asks about.
#[derive(Debug, Clone, Default)]
pub struct StatusQuery {
    pub export_id: Option<String>,
    /// The export's `outputDir` or `outputPath`: finds an id this process
    /// does not know, or on its own the latest export written there.
    pub location: Option<PathBuf>,
}

struct Known {
    base: PathBuf,
    running: bool,
    /// Why this process's last run ended without an end in the journal:
    /// another process had the files, or the record could not be written.
    stopped: Option<String>,
}

#[derive(Default)]
struct Inner {
    known: HashMap<String, Known>,
    /// `known` ids, oldest first.
    order: VecDeque<String>,
    worker: Option<std::sync::mpsc::Sender<Work>>,
}

impl Inner {
    fn is_running(&self, id: &str) -> bool {
        self.known.get(id).is_some_and(|known| known.running)
    }

    fn remember(&mut self, store: &JobStore, running: bool) {
        let known = Known {
            base: store.base.clone(),
            running,
            stopped: None,
        };
        if self.known.insert(store.export_id.clone(), known).is_none() {
            self.order.push_back(store.export_id.clone());
        }
        while self.order.len() > MAX_KNOWN {
            let Some(at) = self.order.iter().position(|id| !self.is_running(id)) else {
                break;
            };
            if let Some(id) = self.order.remove(at) {
                self.known.remove(&id);
            }
        }
    }
}

/// The process's export jobs.
#[derive(Default)]
pub struct ExportJobs {
    inner: Mutex<Inner>,
    changed: Condvar,
    /// Called with an output's index once its file is closed, before that is
    /// recorded: tests hold a job there.
    #[cfg(test)]
    gate: Option<Box<dyn Fn(usize) + Send + Sync>>,
}

impl ExportJobs {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    #[cfg(test)]
    fn with_gate(gate: impl Fn(usize) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            gate: Some(Box::new(gate)),
            ..Self::default()
        })
    }

    pub fn global() -> &'static Arc<Self> {
        static GLOBAL: OnceLock<Arc<ExportJobs>> = OnceLock::new();
        GLOBAL.get_or_init(Self::new)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Start `request` on `state`, or join the export its id already names.
    /// Returns the id once the job is recorded; it may only be waiting.
    pub fn start(
        self: &Arc<Self>,
        request: ExportRequest,
        state: SharedState,
    ) -> Result<String, ExportJobError> {
        let export_id = match &request.export_id {
            Some(id) if valid_id(id) => id.clone(),
            Some(id) => return Err(ExportJobError::InvalidId(id.clone())),
            None => new_id(),
        };
        let output = std::path::absolute(&request.output)
            .map_err(|e| ExportJobError::record(&request.output, e))?;
        let store = JobStore::new(&request.base(&output), &export_id);
        // Held to the end: two calls with one id never both start it.
        let mut inner = self.lock();
        if let Some(known) = inner.known.get(&export_id) {
            if known.base != store.base {
                return Err(ExportJobError::Conflict {
                    export_id,
                    detail: format!("its files in {}", known.base.display()),
                });
            }
        }
        if self.join(&inner, &store, &request, &output)? {
            if !inner.is_running(&export_id) {
                inner.remember(&store, false);
            }
            return Ok(export_id);
        }
        if inner.known.values().filter(|known| known.running).count() >= MAX_WAITING {
            return Err(ExportJobError::TooMany);
        }
        if request.outputs.is_empty() && store.load()?.is_none() {
            return Err(ExportJobError::NothingToExport);
        }
        let folder = store.base.join(journal::JOB_DIR);
        create_job_dir(&request, &folder).map_err(|e| ExportJobError::record(&folder, e))?;
        let Some(lock) = store.lock_past_probes()? else {
            // Another process took it since: the caller follows that run.
            inner.remember(&store, false);
            return Ok(export_id);
        };
        // Read again under the lock: it may have ended in between.
        let earlier = store.load()?;
        if earlier
            .as_ref()
            .is_some_and(|journal| journal.done.is_some())
        {
            drop(lock);
            inner.remember(&store, false);
            return Ok(export_id);
        }
        // Nothing lands before the source line, so without one there is
        // nothing to keep.
        let resumed = earlier.filter(|journal| journal.source.is_some());
        let spec = match &resumed {
            Some(journal) => {
                if !status::same_source(journal.source.as_ref(), &runner::source_of(&state)) {
                    drop(lock);
                    return Err(ExportJobError::SourceChanged { export_id });
                }
                journal.spec.clone()
            }
            None if request.outputs.is_empty() => {
                drop(lock);
                return Err(ExportJobError::NothingToExport);
            }
            None => {
                let spec = JobSpec {
                    export_id: export_id.clone(),
                    kind: request.kind,
                    format: request.format,
                    output: output.to_string_lossy().into_owned(),
                    scale: request.scale,
                    time_ms: request.time_ms,
                    outputs: request.outputs,
                };
                store.create(&spec)?;
                spec
            }
        };
        let work = Work {
            jobs: Arc::clone(self),
            store: store.clone(),
            spec,
            given_output: request.output,
            resumed: resumed.is_some(),
            state,
            lock,
        };
        self.send(&mut inner, work)?;
        inner.remember(&store, true);
        Ok(export_id)
    }

    /// Whether `store` already holds this export, running or ended, so there
    /// is nothing to start. `false` for a new or an interrupted one.
    fn join(
        &self,
        inner: &Inner,
        store: &JobStore,
        request: &ExportRequest,
        output: &Path,
    ) -> Result<bool, ExportJobError> {
        let Some(journal) = store.load()? else {
            return Ok(false);
        };
        let spec = &journal.spec;
        let conflict = if spec.kind != request.kind || Path::new(&spec.output) != output {
            Some(format!("output {}", spec.output))
        } else if spec.format != request.format {
            Some(format!("format {}", spec.format))
        } else if spec.time_ms != request.time_ms {
            Some(format!("timeMs {}", spec.time_ms))
        } else {
            None
        };
        if let Some(detail) = conflict {
            return Err(ExportJobError::Conflict {
                export_id: store.export_id.clone(),
                detail,
            });
        }
        match self.state_of(inner, store, &journal) {
            ExportState::Interrupted => Ok(false),
            ExportState::Stale => Err(ExportJobError::Stale {
                export_id: store.export_id.clone(),
            }),
            _ => Ok(true),
        }
    }

    fn state_of(&self, inner: &Inner, store: &JobStore, journal: &journal::Journal) -> ExportState {
        ExportState::of(store, journal, || {
            inner.is_running(&store.export_id) || store.is_locked()
        })
    }

    /// Hand `work` to the worker thread, starting it on first use.
    fn send(&self, inner: &mut Inner, work: Work) -> Result<(), ExportJobError> {
        let work = match &inner.worker {
            Some(worker) => match worker.send(work) {
                Ok(()) => return Ok(()),
                Err(std::sync::mpsc::SendError(work)) => work,
            },
            None => work,
        };
        let journal = work.store.journal_path();
        let (sender, receiver) = std::sync::mpsc::channel::<Work>();
        std::thread::Builder::new()
            .name("de-export-jobs".into())
            // The connection threads' size: layout recurses as deep there.
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                while let Ok(work) = receiver.recv() {
                    work.run();
                }
            })
            .map_err(|e| ExportJobError::record(&journal, e))?;
        // A fresh receiver is alive, so this cannot fail.
        let _ = sender.send(work);
        inner.worker = Some(sender);
        Ok(())
    }

    fn finished(&self, export_id: &str, stopped: Option<String>) {
        if let Some(known) = self.lock().known.get_mut(export_id) {
            known.running = false;
            known.stopped = stopped;
        }
        self.changed.notify_all();
    }

    /// What became of an export. Reads only; never starts anything.
    pub fn status(&self, query: &StatusQuery) -> Result<ExportStatus, ExportJobError> {
        // The lock makes the running flag and the journal agree.
        let inner = self.lock();
        let store = find(&inner, query)?;
        let known = inner.known.get(&store.export_id);
        let stopped = known.and_then(|known| known.stopped.clone());
        let journal = match (store.load(), &stopped) {
            (Ok(Some(journal)), _) => journal,
            // The record went away with the reason it could not be kept.
            (_, Some(reason)) => {
                return Err(ExportJobError::Stopped {
                    export_id: store.export_id,
                    reason: reason.clone(),
                })
            }
            (Err(error), None) => return Err(error),
            (Ok(None), None) => {
                return Err(ExportJobError::NotFound {
                    what: format!("export {}", store.export_id),
                })
            }
        };
        let state = self.state_of(&inner, &store, &journal);
        let stopped = stopped.filter(|_| state == ExportState::Interrupted);
        Ok(ExportStatus {
            store,
            journal,
            state,
            stopped,
        })
    }

    /// Wait until an export this process started or joined has ended.
    pub fn wait(&self, export_id: &str) -> Result<ExportStatus, ExportJobError> {
        let query = StatusQuery {
            export_id: Some(export_id.to_string()),
            location: None,
        };
        loop {
            let status = self.status(&query)?;
            if status.state != ExportState::Running {
                return Ok(status);
            }
            // Wakes at once for a job of this process, else by polling.
            let inner = self.lock();
            if !inner.is_running(export_id) {
                drop(inner);
                std::thread::sleep(FOREIGN_POLL);
                continue;
            }
            drop(
                self.changed
                    .wait_while(inner, |inner| inner.is_running(export_id)),
            );
        }
    }

    /// Wait up to `limit` for every export of this process to end.
    pub fn wait_idle(&self, limit: Duration) {
        let until = Instant::now() + limit;
        let mut inner = self.lock();
        while inner.known.values().any(|known| known.running) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            inner = self
                .changed
                .wait_timeout(inner, left)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }
}

fn find(inner: &Inner, query: &StatusQuery) -> Result<JobStore, ExportJobError> {
    if let Some(id) = &query.export_id {
        // Checked before it becomes part of a path.
        if !valid_id(id) {
            return Err(ExportJobError::InvalidId(id.clone()));
        }
        if let Some(known) = inner.known.get(id) {
            return Ok(JobStore::new(&known.base, id));
        }
    }
    let Some(location) = &query.location else {
        return Err(match &query.export_id {
            Some(id) => ExportJobError::NotFound {
                what: format!("export {id}"),
            },
            None => ExportJobError::MissingQuery,
        });
    };
    let location =
        std::path::absolute(location).map_err(|e| ExportJobError::record(location, e))?;
    // A folder holds its records; a deck file sits beside them.
    let bases = [location.clone(), parent_of(&location)];
    let found = match &query.export_id {
        Some(id) => bases
            .iter()
            .map(|base| JobStore::new(base, id))
            .find(|store| store.journal_path().is_file()),
        None => bases
            .iter()
            .flat_map(|base| JobStore::in_folder(base))
            .find(|store| {
                matches!(store.load(), Ok(Some(journal))
                    if Path::new(&journal.spec.output) == location)
            }),
    };
    found.ok_or_else(|| ExportJobError::NotFound {
        what: match &query.export_id {
            Some(id) => format!("export {id} at {}", location.display()),
            None => format!("an export to {}", location.display()),
        },
    })
}

/// A deck file never creates the folder it was told to go into; the other
/// exports create theirs.
fn create_job_dir(request: &ExportRequest, folder: &Path) -> std::io::Result<()> {
    if request.is_folder() {
        return std::fs::create_dir_all(folder);
    }
    match std::fs::create_dir(folder) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        created => created,
    }
}

/// Ids become file names.
fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn new_id() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("exp-{millis:x}-{:x}-{sequence:x}", std::process::id())
}

#[cfg(test)]
#[path = "export_jobs/tests.rs"]
mod tests;
