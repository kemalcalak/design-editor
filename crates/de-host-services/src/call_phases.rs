//! Where a live MCP call spends its time, as process-wide totals the
//! large-document benchmark reads (`tests/live_mcp_perf.rs`).
//!
//! A call crosses two threads and several crates' seams, so an end-to-end
//! number alone never says which step to fix. Each step adds its duration
//! to one relaxed atomic: two clock reads and one add per step, a handful
//! of steps per call, so the hooks stay on in every build.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// One step of a live call. The `Ui*` ones run on the UI thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Waiting for another request to release the state lock.
    LockWait,
    /// The whole snapshot round trip, UI work included.
    SnapshotWait,
    /// Turning the shared snapshot into the request's own state.
    Materialize,
    /// Building the tool registry (tools read the state here).
    Registry,
    /// Running the tool, applying and serialising, minus the nested steps.
    Dispatch,
    /// Placing new page roots.
    Placement,
    /// The whole apply round trip, UI work included.
    ApplyWait,
    /// Repeating the applied write on the request's own state.
    LocalApply,
    /// Freeing the request's state.
    Teardown,
    /// The pump sharing the document for a snapshot.
    UiSnapshot,
    /// The pump applying a command.
    UiApply,
    /// The pump's before / after scans, repairs and animation bookkeeping.
    UiRepairs,
}

impl Phase {
    /// Every phase, in report order.
    pub const ALL: [Phase; 12] = [
        Phase::LockWait,
        Phase::SnapshotWait,
        Phase::Materialize,
        Phase::Registry,
        Phase::Dispatch,
        Phase::Placement,
        Phase::ApplyWait,
        Phase::LocalApply,
        Phase::Teardown,
        Phase::UiSnapshot,
        Phase::UiApply,
        Phase::UiRepairs,
    ];
}

static TOTAL_NS: [AtomicU64; Phase::ALL.len()] = [const { AtomicU64::new(0) }; Phase::ALL.len()];

/// Run `work` and add its duration to `phase`.
pub(crate) fn timed<T>(phase: Phase, work: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let out = work();
    TOTAL_NS[phase as usize].fetch_add(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
    out
}

/// Nanoseconds per phase since the last [`take`], in [`Phase::ALL`] order.
pub fn take() -> [u64; Phase::ALL.len()] {
    std::array::from_fn(|i| TOTAL_NS[i].swap(0, Ordering::Relaxed))
}
