//! The write an MCP call hands its host to apply (split out of
//! `mcp_serve.rs` at the 800-line cap).

use de_editor_core::nesting_depth::NestingRefusal;
use de_editor_core::{EditorCommand, EditorState};
use de_mcp::{tool_response_to_json, ToolCall, ToolErrorCode, ToolResponse};

/// One MCP write as the host should apply it.
pub struct McpWrite<'a> {
    /// The command to apply: the tool's own, or its root-placed form (#37).
    pub command: &'a EditorCommand,
    /// The tool's own command when `command` is the placed form. Placement
    /// names the new roots by the ids the insert will mint on the state it
    /// was computed against, so a host whose document may have moved on
    /// since (the live UI thread) applies this instead when the revision
    /// differs: an unplaced insert, never a move of somebody else's node.
    pub unplaced: Option<&'a EditorCommand>,
    /// `document_revision()` of the state placement was computed against.
    pub revision: u64,
}

/// What became of one write.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct WriteAnswer {
    pub(crate) applied: bool,
    /// Why it was refused, when it would have nested too deep. Only the
    /// state the write was tried on knows.
    pub(crate) too_deep: Option<NestingRefusal>,
}

impl From<bool> for WriteAnswer {
    fn from(applied: bool) -> Self {
        Self {
            applied,
            too_deep: None,
        }
    }
}

impl WriteAnswer {
    /// Run `write` on `state`; a refusal carries the reason `state` recorded.
    pub(crate) fn of(
        state: &mut EditorState,
        write: impl FnOnce(&mut EditorState) -> bool,
    ) -> Self {
        // A host may refuse a write without trying it.
        state.forget_nesting_refusal();
        let applied = write(state);
        Self {
            applied,
            too_deep: state.nesting_refusal().filter(|_| !applied),
        }
    }
}

/// The reply to a call whose write the document refused for its depth
/// (#464): the reason instead of the generic "host rejected command", so an
/// agent stops nesting rather than retrying.
pub(super) fn name_deep_nesting(
    response: Option<String>,
    call: Option<&ToolCall>,
    too_deep: Option<NestingRefusal>,
) -> Option<String> {
    let (Some(call), Some(error)) = (call, too_deep) else {
        return response;
    };
    Some(tool_response_to_json(&ToolResponse::Err {
        id: call.id.clone(),
        code: ToolErrorCode::InvalidArgument,
        message: format!("{error}; nothing was changed"),
    }))
}
