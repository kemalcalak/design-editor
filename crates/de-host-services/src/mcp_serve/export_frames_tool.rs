//! MCP tools `export_frames` and `get_deck_boards`.
//!
//! `export_frames` writes every top-level frame on the active page into a
//! directory, one file each — the batch the desktop's Export panel has run
//! since `v0.8.3`, which an agent previously had to imitate by calling
//! `export_item` once per frame and inventing its own file names.
//!
//! Naming and filtering are not re-derived here: `plan_frame_exports` already
//! resolves collisions, caps long AI-authored names, and skips hidden frames
//! (the exporter paints them empty, so including them would only manufacture
//! failures). Re-implementing any of that would drift from what the panel
//! writes.
//!
//! It runs as an export job (#280, `export_job_tools`): `exportId` and `wait`
//! are optional, and the reply also names the job.
//!
//! `get_deck_boards` is the read half. Slideshow *control* is deliberately not
//! here: entering preview is a host mode transition, not document state, and a
//! file-backed MCP session has no window to present in. What an agent can use
//! is the board list a deck export will walk, so it can verify the deck before
//! writing one.

use std::collections::BTreeMap;
use std::path::PathBuf;

use de_editor_core::shared_state::SharedState;
use de_editor_core::EditorState;
use de_mcp::{McpTool, ToolErrorCode, ToolOutcome};

use crate::export_jobs::journal::{JobKind, PlannedOutput};
use crate::export_jobs::ExportRequest;

pub struct ExportFrames {
    state: SharedState,
}

impl McpTool for ExportFrames {
    fn name(&self) -> &str {
        "export_frames"
    }

    fn call(&self, args: &BTreeMap<String, String>) -> ToolOutcome {
        match de_mcp::parse_time_ms_arg(args) {
            Ok(time_ms) => self.export(args, time_ms.unwrap_or(0.0)),
            Err((code, message)) => ToolOutcome::Err(code, message),
        }
    }
}

impl ExportFrames {
    fn export(&self, args: &BTreeMap<String, String>, time_ms: f64) -> ToolOutcome {
        let directory = match args.get("outputDir").map(|value| value.trim()) {
            Some(directory) if !directory.is_empty() => PathBuf::from(directory),
            _ => {
                return ToolOutcome::Err(
                    ToolErrorCode::MissingArgument,
                    "outputDir is required — export_frames writes one file per frame".into(),
                );
            }
        };
        let extension = args
            .get("format")
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .unwrap_or("png");
        if !matches!(extension, "png" | "jpeg" | "jpg" | "webp" | "svg") {
            return ToolOutcome::Err(
                ToolErrorCode::InvalidArgument,
                format!("unknown format {extension:?}: must be one of png, jpeg, webp, svg"),
            );
        }

        let outputs: Vec<PlannedOutput> =
            de_editor_core::export_batch::plan_frame_exports(&self.state, extension)
                .into_iter()
                .map(|target| PlannedOutput {
                    id: target.node_id.to_string(),
                    file: target.file_name,
                })
                .collect();
        // Nothing to export is only an error for a new export, which the job
        // decides: the id may name one that already ran.
        if !outputs.is_empty() {
            if let Err(error) = std::fs::create_dir_all(&directory) {
                return ToolOutcome::Err(
                    ToolErrorCode::Internal,
                    format!("cannot create {}: {error}", directory.display()),
                );
            }
        }
        super::export_job_tools::run(
            args,
            ExportRequest {
                export_id: None,
                kind: JobKind::Frames,
                format: extension.to_string(),
                output: directory,
                scale: self.state.editor_ui.export_scale,
                time_ms,
                outputs,
            },
            &self.state,
        )
    }
}

pub struct GetDeckBoards {
    state: EditorState,
}

impl McpTool for GetDeckBoards {
    fn name(&self) -> &str {
        "get_deck_boards"
    }

    fn call(&self, _args: &BTreeMap<String, String>) -> ToolOutcome {
        let boards = de_editor_core::preview_slideshow::active_page_boards(&self.state);
        ToolOutcome::OkJson(
            serde_json::json!({ "count": boards.len(), "boards": boards }).to_string(),
        )
    }
}

/// The tool on the request's shared state.
pub fn export_frames_shared(state: SharedState) -> ExportFrames {
    ExportFrames { state }
}

/// [`export_frames_shared`] on a copy of `state`.
#[cfg(test)]
pub fn export_frames_snapshot(state: &EditorState) -> ExportFrames {
    export_frames_shared(SharedState::copied(state))
}

/// Registration is gated on the requested tool, so this clone happens only
/// when the tool being invoked is this one.
pub fn get_deck_boards_snapshot(state: &EditorState) -> GetDeckBoards {
    GetDeckBoards {
        state: state.clone(),
    }
}
