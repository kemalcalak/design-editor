//! Why an edit was refused for its depth, and how the user hears of it.

use super::{NestingDepthError, MAX_NODE_DEPTH};
use crate::editor_toast::EditorToastLevel;
use crate::gesture_step::HistoryStep;
use crate::state::EditorState;

/// The two ways an edit nests too deep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NestingRefusal {
    /// The document itself would pass the limit and not open again.
    Nodes,
    /// The document stays flat, but component instances shown inside each
    /// other would pass the limit, and the canvas would leave content out.
    Instances,
}

impl From<NestingDepthError> for NestingRefusal {
    fn from(_: NestingDepthError) -> Self {
        Self::Nodes
    }
}

impl std::fmt::Display for NestingRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Nodes => NestingDepthError.fmt(f),
            Self::Instances => write!(
                f,
                "component instances would nest deeper than {MAX_NODE_DEPTH} levels with their content"
            ),
        }
    }
}

impl std::error::Error for NestingRefusal {}

impl NestingRefusal {
    /// Locale key of the canvas message (`{{limit}}`).
    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Nodes => "nesting.refused",
            Self::Instances => "nesting.instancesRefused",
        }
    }
}

/// Locale key of the message for an opened document that has cut instances
/// (`{{limit}}`).
pub const CUT_INSTANCES_TOAST_KEY: &str = "nesting.instancesCut";

/// Locale key of the message for a refused drag whose nodes could not all go
/// back to where they came from (`{{limit}}`).
pub const NOT_ALL_BACK_TOAST_KEY: &str = "nesting.notAllBack";

impl EditorState {
    /// Record why the edit under way is refused, for
    /// [`Self::say_nesting_refusal`] and [`Self::nesting_refusal`].
    pub(crate) fn refuse_nesting(&mut self, refusal: impl Into<NestingRefusal>) {
        self.nesting_refused = Some(refusal.into());
    }

    /// True when `checked` allows the write under way; else record why not,
    /// if it is about depth.
    pub(crate) fn admits<E: Into<Option<NestingRefusal>>>(
        &mut self,
        checked: Result<(), E>,
    ) -> bool {
        let Err(refusal) = checked else {
            return true;
        };
        if let Some(refusal) = refusal.into() {
            self.refuse_nesting(refusal);
        }
        false
    }

    /// Why the command [`Self::apply`] just refused did not apply: the
    /// reason when it would have nested nodes too deep, `None` for any
    /// other.
    pub fn nesting_refusal(&self) -> Option<NestingRefusal> {
        self.nesting_refused
    }

    /// Drop the reason an earlier edit left. A host that hands the state to
    /// somebody else's write does this first; every command does it itself.
    pub fn forget_nesting_refusal(&mut self) {
        self.nesting_refused = None;
    }

    /// Run an edit the user made and say in a toast when it was refused
    /// because it would nest too deep. Every canvas edit that places nodes
    /// goes through here: a refused one changes nothing on screen, so
    /// without the message it looks like the app ignored the user. Returns
    /// what `edit` returned, and whether there is a toast to paint.
    pub fn say_nesting_refusal<T>(
        &mut self,
        now_ms: u64,
        edit: impl FnOnce(&mut Self) -> T,
    ) -> (T, bool) {
        let (outcome, refusal) = self.with_nesting_refusal(edit);
        if let Some(refusal) = refusal {
            self.show_nesting_toast(refusal.i18n_key(), now_ms);
        }
        (outcome, refusal.is_some())
    }

    /// [`Self::say_nesting_refusal`] for the edit that ends a gesture whose
    /// undo step is `step`. A drag has already moved nodes on the way, so a
    /// refused end puts them back where the gesture found them and leaves no
    /// undo step. What another writer changed meanwhile stays (see
    /// [`crate::gesture_step`]); if a node cannot go back because of it, the
    /// message says so. True when the document changed.
    pub fn finish_gesture(
        &mut self,
        step: Option<HistoryStep>,
        now_ms: u64,
        edit: impl FnOnce(&mut Self) -> bool,
    ) -> bool {
        let mut step = step;
        if let Some(step) = step.as_mut() {
            step.notice_writes(self);
        }
        // A drop of several nodes places some before it refuses one.
        let shared = step.as_ref().is_some_and(HistoryStep::others_wrote);
        let before_edit = shared.then(|| self.snapshot_for_history());
        let (changed, refusal) = self.with_nesting_refusal(edit);
        let Some(refusal) = refusal else {
            return changed;
        };
        let undone = match (step, before_edit) {
            (Some(step), Some(before_edit)) => {
                self.restore(before_edit);
                self.take_gesture_back(&step)
            }
            (Some(step), None) => {
                self.drop_history_step(step);
                true
            }
            (None, _) => !changed,
        };
        let key = match undone {
            true => refusal.i18n_key(),
            false => NOT_ALL_BACK_TOAST_KEY,
        };
        self.show_nesting_toast(key, now_ms);
        true
    }

    /// Run `edit` and return the refusal it recorded, if any.
    fn with_nesting_refusal<T>(
        &mut self,
        edit: impl FnOnce(&mut Self) -> T,
    ) -> (T, Option<NestingRefusal>) {
        // An MCP write may have left its own reason behind.
        self.nesting_refused = None;
        let outcome = edit(self);
        (outcome, self.nesting_refused.take())
    }

    /// Say that this just opened document is not drawn whole
    /// ([`super::cut_instances`]).
    pub fn say_cut_instances(&mut self, now_ms: u64) {
        self.show_nesting_toast(CUT_INSTANCES_TOAST_KEY, now_ms);
    }

    fn show_nesting_toast(&mut self, key: &str, now_ms: u64) {
        let args = vec![("limit".to_string(), MAX_NODE_DEPTH.to_string())];
        self.editor_ui
            .show_toast(key, args, EditorToastLevel::Warn, now_ms);
    }
}
