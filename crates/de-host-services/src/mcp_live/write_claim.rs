//! What happens to a live write the UI thread is slow to answer (#503).
//!
//! The connection used to stop waiting after 15 s and report the write as
//! rejected while it stayed queued, so an agent that retried got its content
//! twice. Now the two sides settle it through one [`WriteClaim`]: the UI
//! takes it before it applies the write, the connection takes it when its
//! wait runs out, and only the first take counts. So a write is either
//! withdrawn before it starts, and never applies, or it has started and the
//! connection waits on for its real result.

use super::*;

/// The right to decide a queued write, held by whichever side takes it first.
#[derive(Clone, Default)]
pub(super) struct WriteClaim(Arc<AtomicBool>);

impl WriteClaim {
    /// `true` for the first caller only.
    pub(super) fn take(&self) -> bool {
        !self.0.swap(true, Ordering::AcqRel)
    }
}

/// How long a connection waits for the UI thread on one write.
#[derive(Debug, Clone, Copy)]
pub(super) struct WriteWaits {
    /// For the UI to finish it, before it is withdrawn if still queued.
    pub(super) queued: Duration,
    /// Then, for a write the UI has started. Together with `queued` this
    /// stays under the 60 s after which `de` and common MCP clients give up
    /// on a call, so the client still hears what became of its write.
    pub(super) started: Duration,
}

impl Default for WriteWaits {
    fn default() -> Self {
        Self {
            queued: UI_ACK_TIMEOUT,
            started: Duration::from_secs(30),
        }
    }
}

/// The writes of one MCP message on their way to the UI thread. The tool
/// dispatcher only takes "applied" or "rejected"; a write that is neither
/// (withdrawn, or still being applied) is kept for [`Self::finish`] to answer
/// the message with.
pub(super) struct RemoteWrites<'a> {
    req_tx: &'a Sender<UiRequest>,
    wake_ui: &'a UiWake,
    shared: &'a LiveShared,
    landed: bool,
    unsettled: Option<McpLiveError>,
}

impl<'a> RemoteWrites<'a> {
    pub(super) fn new(
        req_tx: &'a Sender<UiRequest>,
        wake_ui: &'a UiWake,
        shared: &'a LiveShared,
    ) -> Self {
        Self {
            req_tx,
            wake_ui,
            shared,
            landed: false,
            unsettled: None,
        }
    }

    /// Have the UI thread apply `cmd`; not applied when it did not report it
    /// so. Nothing more is sent once a write is unsettled.
    pub(super) fn apply(
        &mut self,
        tool_name: &str,
        cmd: &EditorCommand,
        unplaced: Option<Box<UnplacedWrite>>,
    ) -> WriteAnswer {
        if self.unsettled.is_some() {
            return false.into();
        }
        let tool_name = tool_name.to_string();
        let waits = self.shared.write_waits;
        match request_apply(
            self.req_tx,
            self.wake_ui,
            waits,
            tool_name,
            cmd.clone(),
            unplaced,
        ) {
            Ok(answer) => {
                self.landed |= answer.applied;
                answer
            }
            Err(e) => {
                eprintln!("design-editor mcp: apply failed: {e}");
                if matches!(e, McpLiveError::Busy(_) | McpLiveError::WritePending { .. }) {
                    self.unsettled = Some(e);
                }
                false.into()
            }
        }
    }

    /// The error to answer the whole message with instead of its reply. A
    /// withdrawn write behind one that landed (several calls in one message)
    /// keeps the reply, which says so per call: "retry" would repeat the
    /// first.
    pub(super) fn finish(self) -> Result<(), McpLiveError> {
        match self.unsettled {
            Some(McpLiveError::Busy(_)) if self.landed => Ok(()),
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}
