//! One JSON-RPC message through the tool registry: what every transport
//! (stdio, HTTP, the live editor) shares. Split out of `mcp_serve.rs` at
//! the 800-line cap.

use super::*;
use crate::call_phases::{timed, Phase};

/// [`process_message_with_write_applier`] for hosts that apply against the
/// same state the call was dispatched on, so the placed command is always
/// the right one.
pub fn process_message_with_applier<F>(
    state: &mut EditorState,
    line: &str,
    mut apply: F,
) -> Result<Option<String>, McpServeError>
where
    F: FnMut(&str, &mut EditorState, &EditorCommand) -> bool,
{
    process_message_with_write_applier(state, line, |tool_name, state, write| {
        apply(tool_name, state, write.command)
    })
}

pub fn process_message_with_write_applier<F>(
    state: &mut EditorState,
    line: &str,
    apply: F,
) -> Result<Option<String>, McpServeError>
where
    F: FnMut(&str, &mut EditorState, &McpWrite) -> bool,
{
    // The guard puts the state back when it drops, also while a panicking
    // tool unwinds, so `state` is never left hollow.
    dispatch_message(&mut TakenState::new(state), line, false, apply)
}

/// [`process_message_with_write_applier`] for a host whose document lives
/// elsewhere (the live editor's UI thread): `apply` sends the write there and
/// answers whether it landed. `state` catches up only if the message holds
/// another write to place against it; every tool's answer is made before its
/// write applies, so nothing else reads it, and copying the document for
/// that cost as much as the write.
pub(crate) fn process_message_with_remote_applier<F>(
    state: &mut SharedState,
    line: &str,
    mut apply: F,
) -> Result<Option<String>, McpServeError>
where
    F: FnMut(&str, &McpWrite) -> bool,
{
    let mut landed: Option<EditorCommand> = None;
    dispatch_with(state, line, false, |tool_name, call, state, cmd| {
        if let Some(earlier) = landed.take() {
            let _ = timed(Phase::LocalApply, || state.apply(earlier));
        }
        let revision = state.document_revision();
        let placed = place(state, tool_name, call, cmd);
        let write = McpWrite {
            command: placed.as_ref().unwrap_or(cmd),
            unplaced: placed.is_some().then_some(cmd),
            revision,
        };
        let applied = apply(tool_name, &write);
        if applied {
            landed = Some(write.command.clone());
        }
        applied
    })
}

/// [`process_message_with_write_applier`] for a read a live host answers
/// from a narrowed snapshot (#456). The host refuses any write the call
/// makes and runs it again on the whole document, so `execute` renders and
/// exports here only when its script writes nothing: the full run does it
/// otherwise, once.
pub(crate) fn process_narrowed_read<F>(
    state: &mut EditorState,
    line: &str,
    apply: F,
) -> Result<Option<String>, McpServeError>
where
    F: FnMut(&str, &mut EditorState, &McpWrite) -> bool,
{
    dispatch_message(&mut TakenState::new(state), line, true, apply)
}

fn dispatch_message<F>(
    state: &mut SharedState,
    line: &str,
    narrowed_read: bool,
    mut apply: F,
) -> Result<Option<String>, McpServeError>
where
    F: FnMut(&str, &mut EditorState, &McpWrite) -> bool,
{
    dispatch_with(state, line, narrowed_read, |tool_name, call, state, cmd| {
        let revision = state.document_revision();
        let placed = place(state, tool_name, call, cmd);
        let write = McpWrite {
            command: placed.as_ref().unwrap_or(cmd),
            unplaced: placed.is_some().then_some(cmd),
            revision,
        };
        apply(tool_name, state, &write)
    })
}

/// New page roots land in free canvas space, in front (#37). Placing before
/// the host applier runs gives every transport the same command to apply.
fn place(
    state: &SharedState,
    tool_name: &str,
    call: Option<&de_mcp::ToolCall>,
    cmd: &EditorCommand,
) -> Option<EditorCommand> {
    let call = call?;
    timed(Phase::Placement, || {
        de_mcp::root_placement::place_new_roots(state, tool_name, &call.arguments, cmd)
    })
}

/// Run `line` on `shared`; `write` lands each command a tool returns.
fn dispatch_with<W>(
    shared: &mut SharedState,
    line: &str,
    narrowed_read: bool,
    mut write: W,
) -> Result<Option<String>, McpServeError>
where
    W: FnMut(&str, Option<&de_mcp::ToolCall>, &mut SharedState, &EditorCommand) -> bool,
{
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    // MCP handshake / discovery methods short-circuit the tool dispatcher.
    match sniff_method(trimmed).as_deref() {
        Some("initialize") => {
            return Ok(sniff_id_raw(trimmed).map(|id| initialize_response(&id)));
        }
        Some("tools/list") => {
            return Ok(sniff_id_raw(trimmed)
                .map(|id| tools_list_response(&id, shared, debug_tools_enabled())));
        }
        Some("notifications/initialized") | Some("initialized") => {
            return Ok(None); // notification — no response required
        }
        Some("ping") => {
            return Ok(sniff_id_raw(trimmed)
                .map(|id| ping_response(&id, headless_token_from_env().as_deref())));
        }
        _ => {}
    }
    // Fall through: tools/call or legacy direct dispatch. The
    // registry snapshots `state` at build time, so it no longer
    // borrows it once the applier closure mutates it.
    let call = de_mcp::parse_tool_call(trimmed);
    let requested_tool = call.as_ref().map(|call| call.tool.clone());
    // `save_document` writes library links relative to the file it saves.
    let save_target = call
        .as_ref()
        .filter(|call| call.tool == "save_document")
        .and_then(|call| call.arguments.get("filePath"))
        .map(String::as_str);
    // The tools share the request's state instead of each copying it
    // (#456): a read costs no copy, and a write copies at most once, the
    // first time the applier changes a state a tool still holds.
    let registry = timed(Phase::Registry, || {
        rebuild_registry(
            shared,
            requested_tool.as_deref(),
            save_target,
            narrowed_read,
        )
    });
    let mut too_deep = None;
    let response = timed(Phase::Dispatch, || {
        process_tool_message_with_registry(&registry, line, |tool_name, cmd| {
            let applied = write(tool_name, call.as_ref(), shared, cmd);
            // A narrowed read is refused every write and runs again.
            if !applied && !narrowed_read {
                too_deep = shared.nesting_refusal(cmd);
            }
            applied
        })
    });
    // The registry's handles go first, so the state moves back uncopied.
    drop(registry);
    let response = mcp_write::name_deep_nesting(response?, call.as_ref(), too_deep);
    if requested_tool.as_deref() == Some("save_document") {
        preview_hook::after_save_document(response.as_deref());
    }
    Ok(response)
}

/// Dispatch one already-classified tool call through a caller-provided
/// registry. Live hosts use this seam for tools whose complete snapshot is
/// much smaller than an [`EditorState`] (for example `list_pages`) or that do
/// not need state at all (`set_active_page`). The parser, command-application
/// contract, and wire serializer remain the same as the general path above.
///
/// Reports [`McpServeError::Dispatch`] — the `dispatch: ` prefix that used
/// to be baked into a `String` here is now part of that variant's `Display`
/// input, so the message is unchanged.
pub(crate) fn process_tool_message_with_registry<F>(
    registry: &ToolRegistry,
    line: &str,
    mut apply: F,
) -> Result<Option<String>, McpServeError>
where
    F: FnMut(&str, &EditorCommand) -> bool,
{
    let mut out: Vec<u8> = Vec::new();
    {
        let mut input = std::io::Cursor::new(line.as_bytes());
        run_stdio_with_applier(registry, &mut input, &mut out, |tool_name, cmd| {
            apply(tool_name, cmd)
        })
        .map_err(|e| McpServeError::Dispatch(format!("dispatch: {e}")))?;
    }
    let resp = String::from_utf8_lossy(&out).trim().to_string();
    Ok((!resp.is_empty()).then_some(resp))
}
