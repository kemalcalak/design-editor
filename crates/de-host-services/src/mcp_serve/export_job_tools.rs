//! What the file-writing export tools share (#280): running as a job, and
//! `get_export_status`, which reports one.
//!
//! `export_frames` and `export_deck` take two optional arguments:
//!
//! - `exportId`: the caller's name for the export. Calling again with it
//!   joins the export or returns its recorded result, never a second one.
//! - `wait: false`: answer as soon as the export is recorded, with its
//!   status, instead of when it has ended.
//!
//! Without them the call answers what it always did, plus `exportId`,
//! `state` and (when complete) `manifest`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use de_editor_core::shared_state::SharedState;
use de_mcp::{McpTool, ToolErrorCode, ToolOutcome};

use crate::export_jobs::{
    ExportJobError, ExportJobs, ExportRequest, ExportState, ExportStatus, StatusQuery,
};

/// Outcomes per page of `get_export_status` unless `limit` says otherwise.
const DEFAULT_PAGE: usize = 100;
const MAX_PAGE: usize = 1000;

fn text<'a>(args: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    args.get(key)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
}

fn refused(error: ExportJobError) -> ToolOutcome {
    let code = if error.is_argument_error() {
        ToolErrorCode::InvalidArgument
    } else {
        ToolErrorCode::Internal
    };
    ToolOutcome::Err(code, error.to_string())
}

/// Run `request` as a job of `args`' `exportId` and answer as `args`' `wait`
/// asks.
pub(super) fn run(
    args: &BTreeMap<String, String>,
    request: ExportRequest,
    state: &SharedState,
) -> ToolOutcome {
    let wait = match text(args, "wait") {
        None | Some("true") => true,
        Some("false") => false,
        Some(other) => {
            return ToolOutcome::Err(
                ToolErrorCode::InvalidArgument,
                format!("wait must be true or false, got {other:?}"),
            )
        }
    };
    let request = ExportRequest {
        // Present but blank is a mistake, not a request for a fresh id.
        export_id: args.get("exportId").map(|id| id.trim().to_string()),
        ..request
    };
    let jobs = ExportJobs::global();
    let status = jobs.start(request, state.clone()).and_then(|id| {
        if wait {
            jobs.wait(&id)
        } else {
            jobs.status(&StatusQuery {
                export_id: Some(id),
                location: None,
            })
        }
    });
    match status {
        Ok(status) if wait => ended(&status),
        Ok(status) => ToolOutcome::OkJson(status.to_json().to_string()),
        Err(error) => refused(error),
    }
}

/// The reply of a call that waited: the tool's own result and the job's name.
fn ended(status: &ExportStatus) -> ToolOutcome {
    let export_id = &status.store.export_id;
    let done = match &status.journal.done {
        Some(done) => done,
        None => {
            let reason = status.stopped.as_deref();
            return ToolOutcome::Err(
                ToolErrorCode::Internal,
                format!(
                    "export {export_id} stopped before it ended: {}. Call again with this \
                     exportId to finish it",
                    reason.unwrap_or("the server running it is gone")
                ),
            );
        }
    };
    if let Some(error) = &done.error {
        return ToolOutcome::Err(ToolErrorCode::Internal, error.clone());
    }
    let mut result = done.result.clone();
    result["exportId"] = export_id.as_str().into();
    result["state"] = status.state.as_str().into();
    if status.state == ExportState::Complete {
        result["manifest"] = status.manifest_path().into();
    }
    ToolOutcome::OkJson(result.to_string())
}

/// `get_export_status`: reads an export's record. It needs no document, so
/// the live server answers it without the editor ([`answer`]).
pub(super) struct GetExportStatus;

impl McpTool for GetExportStatus {
    fn name(&self) -> &str {
        "get_export_status"
    }

    fn call(&self, args: &BTreeMap<String, String>) -> ToolOutcome {
        let number = |key: &str| {
            text(args, key)
                .map(|raw| {
                    raw.parse::<usize>()
                        .map_err(|_| format!("{key} must be a whole number, got {raw:?}"))
                })
                .transpose()
        };
        let (cursor, limit) = match (number("cursor"), number("limit")) {
            (Ok(cursor), Ok(limit)) => (cursor, limit),
            (Err(message), _) | (_, Err(message)) => {
                return ToolOutcome::Err(ToolErrorCode::InvalidArgument, message)
            }
        };
        let query = StatusQuery {
            export_id: text(args, "exportId").map(str::to_string),
            location: text(args, "location").map(PathBuf::from),
        };
        match ExportJobs::global().status(&query) {
            Ok(status) => {
                let report = match cursor {
                    None => status.to_json(),
                    Some(cursor) => {
                        let limit = limit.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE);
                        status.page_json(cursor, limit)
                    }
                };
                ToolOutcome::OkJson(report.to_string())
            }
            Err(error) => refused(error),
        }
    }
}

/// The reply to `line` when it calls `get_export_status`.
pub(crate) fn answer(line: &str) -> Option<Result<String, super::McpServeError>> {
    // Cheap for everything else: writes carry the large payloads.
    if !line.contains("get_export_status")
        || de_mcp::parse_tool_call(line)?.tool != "get_export_status"
    {
        return None;
    }
    let mut registry = de_mcp::ToolRegistry::default();
    registry.register(Box::new(GetExportStatus));
    Some(
        super::process_tool_message_with_registry(&registry, line, |_, _| false)
            .map(Option::unwrap_or_default),
    )
}

#[cfg(test)]
#[path = "export_job_tools_tests.rs"]
mod tests;
