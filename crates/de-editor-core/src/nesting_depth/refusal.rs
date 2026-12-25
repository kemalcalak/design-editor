//! Why an edit was refused for its depth.

use super::{NestingDepthError, MAX_NODE_DEPTH};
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

impl EditorState {
    /// Record why the edit under way is refused.
    pub(crate) fn refuse_nesting(&mut self, refusal: impl Into<NestingRefusal>) {
        self.nesting_refused = Some(refusal.into());
    }
}
