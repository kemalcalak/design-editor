//! The connections' owned copy of the live document, kept between calls.
//!
//! A tool runs on an owned `EditorState`, so every call used to copy the
//! whole document off the UI's shared snapshot and free it again: on a large
//! file that was most of a small write, and a script sending hundreds of
//! them paid it each time. The copy now stays for [`COPY_IDLE`] after a call
//! and the next one only replaces the top-level nodes that changed since
//! (`SharedRequestSnapshot::refresh`), so it always holds the whole, current
//! document, exactly as a fresh copy would.
//!
//! Calls get a [`SharedState`], so one that writes to its state copies it
//! first and never touches the kept one. That second copy is kept too, as a
//! [`SpareCopy`]: the next trial write brings it up to date instead of
//! copying the document again. One request at a time asks for the state (they
//! hold the state lock).

use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};

use de_editor_core::history_snapshot::SharedDoc;
use de_editor_core::request_snapshot::SharedRequestSnapshot;
use de_editor_core::shared_state::SharedState;
use de_editor_core::spare_copy::SpareCopy;

/// How long the copy outlives the last call: it is as large as the document,
/// so it covers a burst of calls and not an idle client.
const COPY_IDLE: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct DocumentCopy {
    kept: Mutex<Option<Kept>>,
    /// What the calls' trial writes are made on.
    spare: SpareCopy,
}

struct Kept {
    state: SharedState,
    /// The capture `state` was built from.
    doc: SharedDoc,
    used: Instant,
}

impl DocumentCopy {
    /// The state `snapshot` describes, reusing the kept copy.
    pub(super) fn materialize(&self, snapshot: SharedRequestSnapshot) -> SharedState {
        let mut kept = self.kept.lock().unwrap_or_else(|poison| {
            // A panic may have left it half refreshed.
            let mut kept = poison.into_inner();
            *kept = None;
            self.kept.clear_poison();
            kept
        });
        let doc = snapshot.shared_doc().clone();
        let state = match kept.take() {
            // Copies only if an earlier call still held the state, which the
            // state lock rules out.
            Some(old) => snapshot.refresh(old.state.into_owned(), &old.doc),
            None => snapshot.into_state(),
        };
        let state = SharedState::with_spare(state, self.spare.clone());
        *kept = Some(Kept {
            state: state.clone(),
            doc,
            used: Instant::now(),
        });
        state
    }

    /// Let go of a copy nobody used for [`COPY_IDLE`]. The accept loop calls
    /// it on every turn, so freeing a large document happens elsewhere.
    pub(super) fn expire_idle(&self) {
        self.expire_after(COPY_IDLE);
    }

    /// [`Self::expire_idle`] with its delay as a parameter (tests).
    pub(super) fn expire_after(&self, idle: Duration) {
        let mut kept = match self.kept.try_lock() {
            Ok(kept) => kept,
            Err(TryLockError::WouldBlock | TryLockError::Poisoned(_)) => return,
        };
        // A call that outlived the copy hands its trial back afterwards.
        let expired = kept.as_ref().is_none_or(|kept| kept.used.elapsed() > idle);
        let old = expired.then(|| (kept.take(), self.spare.take_all()));
        if let Some(old @ ((Some(_), _) | (_, Some(_)))) = old {
            // A refused thread drops it here instead.
            let _ = std::thread::Builder::new()
                .name("de-mcp-live-free".into())
                .spawn(move || drop(old));
        }
    }

    #[cfg(test)]
    pub(super) fn is_kept(&self) -> bool {
        self.kept.lock().expect("copy").is_some()
    }
}

#[cfg(test)]
#[path = "document_copy_tests.rs"]
mod tests;
