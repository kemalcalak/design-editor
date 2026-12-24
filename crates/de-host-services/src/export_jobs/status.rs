//! What an export looks like from outside, read from its journal.

use serde_json::{json, Value};

use super::journal::{JobSource, JobStore, Journal, OutputLine};

/// The hash of a document that could not be hashed; equal to none.
pub(super) const UNKNOWN_HASH: &str = "unknown";

/// The one label an export carries. Only `Complete` means every file is
/// there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportState {
    /// Running or waiting for its turn, in some process.
    Running,
    /// Nobody runs it and it never ended: the server stopped under it.
    Interrupted,
    /// Every expected file was closed and is still there.
    Complete,
    /// It ended with some files failed.
    Partial,
    /// It ended without a usable file.
    Failed,
    /// It ended, but its files were replaced or removed since.
    Stale,
}

impl ExportState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Interrupted => "interrupted",
            Self::Complete => "complete",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::Stale => "stale",
        }
    }

    /// `running` is only asked for a job without an end.
    pub(super) fn of(store: &JobStore, journal: &Journal, running: impl FnOnce() -> bool) -> Self {
        if journal.superseded.is_some() {
            return Self::Stale;
        }
        let Some(done) = &journal.done else {
            return if running() {
                Self::Running
            } else {
                Self::Interrupted
            };
        };
        let outcomes = journal.outcomes();
        let written = |line: &&OutputLine| line.bytes.is_some();
        let landed = outcomes.iter().flatten().filter(|line| written(line));
        if landed
            .clone()
            .any(|line| !store.landed(&journal.spec, line))
        {
            return Self::Stale;
        }
        match landed.count() {
            0 => Self::Failed,
            _ if done.error.is_some() => Self::Failed,
            all if all == outcomes.len() => Self::Complete,
            _ => Self::Partial,
        }
    }
}

/// Whether an export of `earlier` may go on with `now`. The revision is left
/// out: it counts from the last load.
pub(super) fn same_source(earlier: Option<&JobSource>, now: &JobSource) -> bool {
    earlier.is_some_and(|earlier| {
        earlier.document_hash != UNKNOWN_HASH
            && earlier.document_hash == now.document_hash
            && earlier.page_index == now.page_index
    })
}

/// One export's journal and label.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportStatus {
    pub store: JobStore,
    pub journal: Journal,
    pub state: ExportState,
    /// Why this process gave an interrupted export up, when it knows.
    pub stopped: Option<String>,
}

impl ExportStatus {
    /// The fields every report carries.
    fn summary(&self, completed: usize, failed: usize) -> Value {
        let spec = &self.journal.spec;
        let expected = spec.outputs.len();
        let mut value = json!({
            "exportId": spec.export_id,
            "state": self.state.as_str(),
            "kind": spec.kind,
            "format": spec.format,
            "output": de_util::display_path::display_path(std::path::Path::new(&spec.output)),
            "timeMs": spec.time_ms,
            "source": self.journal.source,
            "counts": {
                "expected": expected,
                "completed": completed,
                "failed": failed,
                "pending": expected - completed - failed,
            },
            "cursor": self.journal.log.len(),
        });
        if self.state == ExportState::Complete {
            value["manifest"] = self.manifest_path().into();
        }
        if let Some(by) = &self.journal.superseded {
            value["supersededBy"] = by.as_str().into();
        }
        if let Some(reason) = &self.stopped {
            value["error"] = reason.as_str().into();
        }
        if let Some(done) = &self.journal.done {
            match &done.error {
                Some(error) => value["error"] = error.as_str().into(),
                None => value["result"] = done.result.clone(),
            }
        }
        value
    }

    pub fn manifest_path(&self) -> String {
        de_util::display_path::display_path(&self.store.manifest_path())
    }

    /// The report without a cursor: every expected, completed, failed and
    /// pending output.
    pub fn to_json(&self) -> Value {
        let spec = &self.journal.spec;
        let (mut completed, mut failed, mut pending) = (Vec::new(), Vec::new(), Vec::new());
        for (output, line) in spec.outputs.iter().zip(self.journal.outcomes()) {
            let mut entry = json!({ "id": output.id, "file": output.file });
            match line {
                Some(line) if line.error.is_some() => {
                    entry["error"] = json!(line.error);
                    failed.push(entry);
                }
                // An interrupted export's missing files are written again.
                Some(line)
                    if self.state != ExportState::Interrupted || self.store.landed(spec, line) =>
                {
                    entry["bytes"] = json!(line.bytes);
                    completed.push(entry);
                }
                _ => pending.push(entry),
            }
        }
        let mut value = self.summary(completed.len(), failed.len());
        value["expected"] = spec.outputs.iter().map(|o| o.id.as_str()).collect();
        value["completed"] = completed.into();
        value["failed"] = failed.into();
        value["pending"] = pending.into();
        value
    }

    /// The report from `cursor` on: at most `limit` outcomes in the order
    /// they happened. The journal only grows, so a page never shifts.
    pub fn page_json(&self, cursor: usize, limit: usize) -> Value {
        let outcomes = self.journal.outcomes();
        let failed = outcomes
            .iter()
            .flatten()
            .filter(|line| line.error.is_some())
            .count();
        let completed = outcomes.iter().flatten().count() - failed;
        let from = cursor.min(self.journal.log.len());
        let to = from.saturating_add(limit).min(self.journal.log.len());
        let page: Vec<Value> = self.journal.log[from..to]
            .iter()
            .filter_map(|line| {
                let output = self.journal.spec.outputs.get(line.index)?;
                let mut entry = json!({ "id": output.id, "file": output.file });
                match &line.error {
                    Some(error) => {
                        entry["state"] = "failed".into();
                        entry["error"] = error.as_str().into();
                    }
                    None => {
                        entry["state"] = "completed".into();
                        entry["bytes"] = json!(line.bytes);
                    }
                }
                Some(entry)
            })
            .collect();
        let mut value = self.summary(completed, failed);
        value["outputs"] = page.into();
        value["cursor"] = to.into();
        value["hasMore"] = (to < self.journal.log.len()).into();
        value
    }
}
