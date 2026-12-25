//! UI-thread request helpers — every `UiRequest` round-trip the connection
//! threads make (snapshot / list-pages / apply / screenshot / replace /
//! editor-meta), plus the shared ack timeout and small JSON helpers. Split
//! out of `mcp_live.rs` to keep the spine under the 800-line cap.

use super::*;
use crate::call_phases::{timed, Phase};
use de_editor_core::request_snapshot_pages::SnapshotPages;
use de_editor_core::shared_state::SharedState;

/// Ask the UI thread for a snapshot, waiting at most [`UI_BUSY_WAIT`]
/// (less while the UI is known to be stalled): past it the call is answered
/// busy (#406) instead of holding its client.
#[cfg(test)]
pub(super) fn request_snapshot(
    req_tx: &Sender<UiRequest>,
    wake_ui: &UiWake,
    shared: &LiveShared,
) -> Result<EditorState, McpLiveError> {
    request_snapshot_with_epoch(req_tx, wake_ui, shared).map(|(state, _)| state)
}

/// [`request_snapshot`] plus the host document epoch it was taken in, for
/// a call that reports back which document it read (`save_document`).
pub(super) fn request_snapshot_with_epoch(
    req_tx: &Sender<UiRequest>,
    wake_ui: &UiWake,
    shared: &LiveShared,
) -> Result<(EditorState, u64), McpLiveError> {
    request_snapshot_within(req_tx, wake_ui, shared, UI_BUSY_WAIT)
}

/// [`request_snapshot`] with its wait as a parameter (tests). A request
/// that times out is marked abandoned, so the UI does not copy the state
/// for it once it gets to the queue.
pub(super) fn request_snapshot_within(
    req_tx: &Sender<UiRequest>,
    wake_ui: &UiWake,
    shared: &LiveShared,
    timeout: Duration,
) -> Result<(EditorState, u64), McpLiveError> {
    request_snapshot_scoped(req_tx, wake_ui, shared, timeout, SnapshotPages::All)
}

/// [`request_snapshot_with_epoch`] of only what a call reads (#456): the
/// pages `pages` names, plus what instances on them resolve against.
pub(super) fn request_snapshot_pages(
    req_tx: &Sender<UiRequest>,
    wake_ui: &UiWake,
    shared: &LiveShared,
    pages: SnapshotPages,
) -> Result<(EditorState, u64), McpLiveError> {
    request_snapshot_scoped(req_tx, wake_ui, shared, UI_BUSY_WAIT, pages)
}

/// [`request_snapshot_with_epoch`] on the copy the connections keep through
/// a burst of calls ([`document_copy`]): only what changed since the last
/// call is copied. For the holder of the state lock.
pub(super) fn request_shared_snapshot(
    req_tx: &Sender<UiRequest>,
    wake_ui: &UiWake,
    shared: &LiveShared,
) -> Result<(SharedState, u64), McpLiveError> {
    let live = request_capture(req_tx, wake_ui, shared, UI_BUSY_WAIT, SnapshotPages::All)?;
    let state = materialize(|| shared.document_copy.materialize(live.snapshot));
    Ok((state, live.document_epoch))
}

fn request_snapshot_scoped(
    req_tx: &Sender<UiRequest>,
    wake_ui: &UiWake,
    shared: &LiveShared,
    timeout: Duration,
    pages: SnapshotPages,
) -> Result<(EditorState, u64), McpLiveError> {
    let live = request_capture(req_tx, wake_ui, shared, timeout, pages)?;
    let state = materialize(|| live.snapshot.into_state());
    Ok((state, live.document_epoch))
}

/// The document-sized copy happens here, on the connection thread, not on
/// the UI thread that shared it (#352).
fn materialize<T>(copy: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let state = timed(Phase::Materialize, copy);
    note_snapshot_copy(started.elapsed());
    state
}

fn request_capture(
    req_tx: &Sender<UiRequest>,
    wake_ui: &UiWake,
    shared: &LiveShared,
    timeout: Duration,
    pages: SnapshotPages,
) -> Result<LiveSnapshot, McpLiveError> {
    let timeout = shared.ui_wait(timeout);
    let (ack_tx, ack_rx) = mpsc::sync_channel(1);
    let abandoned = Arc::new(AtomicBool::new(false));
    req_tx
        .send(UiRequest::Snapshot {
            ack: ack_tx,
            abandoned: Arc::clone(&abandoned),
            pages,
        })
        .map_err(|_| {
            McpLiveError::UiThread("UI thread is not accepting MCP snapshot requests".to_string())
        })?;
    wake_ui();
    let result = timed(Phase::SnapshotWait, || ack_rx.recv_timeout(timeout));
    if result.is_err() {
        abandoned.store(true, Ordering::Release);
    }
    recv_read_ack(result, "snapshot", shared, timeout)
}

/// Snapshot copies made by this process, and their total time in ms.
static SNAPSHOT_COPIES: AtomicU64 = AtomicU64::new(0);
static SNAPSHOT_COPY_MS: AtomicU64 = AtomicU64::new(0);
/// A copy slower than this is logged, with the running totals (#406):
/// on a large document every snapshot call copies the whole node tree,
/// which is where its time and transient memory go.
const SLOW_SNAPSHOT_COPY: Duration = Duration::from_millis(500);

fn note_snapshot_copy(took: Duration) {
    let copies = SNAPSHOT_COPIES.fetch_add(1, Ordering::Relaxed) + 1;
    let total_ms = SNAPSHOT_COPY_MS.fetch_add(took.as_millis() as u64, Ordering::Relaxed)
        + took.as_millis() as u64;
    if took >= SLOW_SNAPSHOT_COPY {
        eprintln!(
            "design-editor mcp: copying the document for a call took {} ms ({copies} copies, {total_ms} ms in all since start)",
            took.as_millis()
        );
    }
}

/// `(copies, total ms)` so far.
#[cfg(test)]
pub(super) fn snapshot_copy_stats() -> (u64, u64) {
    (
        SNAPSHOT_COPIES.load(Ordering::Relaxed),
        SNAPSHOT_COPY_MS.load(Ordering::Relaxed),
    )
}

pub(super) fn request_list_pages(
    req_tx: &Sender<UiRequest>,
    wake_ui: &UiWake,
    shared: &LiveShared,
) -> Result<de_mcp::ListPages, McpLiveError> {
    let timeout = shared.ui_wait(UI_BUSY_WAIT);
    let (ack_tx, ack_rx) = mpsc::sync_channel(1);
    req_tx
        .send(UiRequest::ListPages { ack: ack_tx })
        .map_err(|_| {
            McpLiveError::UiThread("UI thread is not accepting MCP page-list requests".to_string())
        })?;
    wake_ui();
    recv_read_ack(ack_rx.recv_timeout(timeout), "page-list", shared, timeout)
}

/// [`recv_with_timeout`] for a read: a timeout is the editor being busy,
/// not a fault, and marks the UI stalled so the next read waits less.
fn recv_read_ack<T>(
    result: Result<T, RecvTimeoutError>,
    label: &str,
    shared: &LiveShared,
    waited: Duration,
) -> Result<T, McpLiveError> {
    if matches!(result, Err(RecvTimeoutError::Timeout)) {
        shared.mark_ui_stalled();
        return Err(McpLiveError::Busy(EditorBusy::UiThread { waited }));
    }
    recv_with_timeout(result, label)
}

/// The live UI applies `write.unplaced` instead of the placed command when
/// its document moved on after the connection's snapshot (#37).
pub(super) fn unplaced_write(write: &crate::mcp_serve::McpWrite) -> Option<Box<UnplacedWrite>> {
    write.unplaced.map(|command| {
        Box::new(UnplacedWrite {
            revision: write.revision,
            command: command.clone(),
        })
    })
}

/// Have the UI thread apply one write. A write it has not started within
/// `waits.queued` is withdrawn and never applies; one it has started is
/// waited for up to `waits.started` more (#503).
pub(super) fn request_apply(
    req_tx: &Sender<UiRequest>,
    wake_ui: &UiWake,
    waits: WriteWaits,
    tool_name: String,
    cmd: EditorCommand,
    unplaced: Option<Box<UnplacedWrite>>,
) -> Result<WriteAnswer, McpLiveError> {
    let (ack_tx, ack_rx) = mpsc::sync_channel(1);
    let claim = WriteClaim::default();
    req_tx
        .send(UiRequest::Apply {
            tool_name,
            cmd,
            unplaced,
            claim: claim.clone(),
            ack: ack_tx,
        })
        .map_err(|_| {
            McpLiveError::UiThread("UI thread is not accepting MCP apply requests".to_string())
        })?;
    wake_ui();
    timed(Phase::ApplyWait, || {
        let mut result = ack_rx.recv_timeout(waits.queued);
        if matches!(result, Err(RecvTimeoutError::Timeout)) {
            if claim.take() {
                let waited = waits.queued;
                return Err(McpLiveError::Busy(EditorBusy::WriteWithdrawn { waited }));
            }
            result = ack_rx.recv_timeout(waits.started);
        }
        if matches!(result, Err(RecvTimeoutError::Timeout)) {
            let waited = waits.queued + waits.started;
            return Err(McpLiveError::WritePending { waited });
        }
        recv_with_timeout(result, "apply")
    })
}

/// Ask the UI thread to render a `debug_screenshot` capture. Bounded
/// wait per the request's own budget (TS `min(timeoutMs ?? 15000,
/// 60000)`) — the same recv-timeout discipline the chat canvas tools
/// use, so a stalled UI pump can never pin the connection thread.
#[cfg(feature = "mcp-debug-tools")]
pub(super) fn request_screenshot(
    req_tx: &Sender<UiRequest>,
    wake_ui: &UiWake,
    req: de_mcp::ScreenshotRequest,
) -> Result<crate::export::screenshot::ScreenshotPng, McpLiveError> {
    let timeout = Duration::from_millis(req.timeout_ms.max(1));
    let spec = screenshot::capture_spec(&req);
    let (ack_tx, ack_rx) = mpsc::sync_channel(1);
    req_tx
        .send(UiRequest::Screenshot { spec, ack: ack_tx })
        .map_err(|_| {
            McpLiveError::UiThread("UI thread is not accepting MCP screenshot requests".to_string())
        })?;
    wake_ui();
    // Two layers: the outer `?` is the UI round-trip (channel closed / ack
    // timed out), the inner `?` is the raster capture itself — both land in
    // `McpLiveError`, the export one via `From<ExportError>`.
    Ok(recv_with_timeout(
        ack_rx.recv_timeout(timeout),
        "screenshot",
    )??)
}

/// Ask the UI thread to swap in an already-loaded document. `Err` is a
/// channel/timeout fault.
/// Load/validation failures are handled before this call and surface as 400.
pub(super) fn request_replace(
    req_tx: &Sender<UiRequest>,
    wake_ui: &UiWake,
    doc: jian_ops_schema::PenDocument,
    editor_meta: de_pen_loader::EditorMeta,
) -> Result<(), McpLiveError> {
    let (ack_tx, ack_rx) = mpsc::sync_channel(1);
    req_tx
        .send(UiRequest::ReplaceDocument {
            doc: Box::new(doc),
            editor_meta,
            ack: ack_tx,
        })
        .map_err(|_| {
            McpLiveError::UiThread(
                "UI thread is not accepting MCP document-sync requests".to_string(),
            )
        })?;
    wake_ui();
    recv_with_timeout(ack_rx.recv_timeout(UI_ACK_TIMEOUT), "document-sync")
}

pub(super) fn request_update_editor_meta(
    req_tx: &Sender<UiRequest>,
    wake_ui: &UiWake,
    editor_meta: de_pen_loader::EditorMeta,
) -> Result<(), McpLiveError> {
    let (ack_tx, ack_rx) = mpsc::sync_channel(1);
    req_tx
        .send(UiRequest::UpdateEditorMeta {
            editor_meta,
            ack: ack_tx,
        })
        .map_err(|_| {
            McpLiveError::UiThread(
                "UI thread is not accepting MCP metadata-sync requests".to_string(),
            )
        })?;
    wake_ui();
    recv_with_timeout(ack_rx.recv_timeout(UI_ACK_TIMEOUT), "metadata-sync")
}

pub(super) fn recv_with_timeout<T>(
    result: Result<T, RecvTimeoutError>,
    label: &str,
) -> Result<T, McpLiveError> {
    match result {
        Ok(v) => Ok(v),
        Err(RecvTimeoutError::Timeout) => Err(McpLiveError::UiThread(format!(
            "timed out waiting for UI {label} ack"
        ))),
        Err(RecvTimeoutError::Disconnected) => Err(McpLiveError::UiThread(format!(
            "UI {label} ack channel closed"
        ))),
    }
}

/// Build a per-instance identity token. Not security-sensitive — it only
/// needs to be distinct across editor instances so the CLI can tell a
/// live server apart from a stale discovery file or a recycled port. pid
/// + start nanos is unique enough (two instances never start at the same
///   nanosecond under the same pid).
pub(super) fn make_live_token() -> String {
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{pid:x}-{nanos:x}")
}

/// Live `ping` reply: Design Editor identity + `mode:"live"` + the instance
/// token, so `de` can distinguish this live canvas server from the
/// headless file server and confirm it owns the discovery file. The
/// identity rides in `_meta` — the MCP spec's extension point — because
/// strict clients validate a ping result as exactly `{ _meta? }` and
/// reject top-level extras (Gemini CLI, issue #199); see
/// `mcp_serve::ping_response`.
pub(super) fn live_ping_response(id_raw: &str, token: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id_raw},"result":{{"_meta":{{"server":"{}","mode":"live","token":"{}"}}}}}}"#,
        crate::mcp_serve::MCP_SERVER_NAME,
        crate::mcp_serve::json_escape(token)
    )
}

pub(super) fn error_json(message: &str) -> String {
    format!(
        r#"{{"error":"{}"}}"#,
        crate::mcp_serve::json_escape(message)
    )
}
