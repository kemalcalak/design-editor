//! MCP tool `export_deck` — writes the active page's boards as a
//! presentation deck in PowerPoint, self-contained HTML, or PDF, or as a
//! HyperFrames video composition.
//!
//! Input: `{ "format": "pptx"|"html"|"pdf"|"hyperframes", "outputPath": String }`
//!
//! Output: `{ "format": String, "path": String, "slides": Number,
//!            "structuredNodes"?: Number, "rasterFallbacks"?: Number }`,
//! plus for `hyperframes`: `{ "compositionPath": String,
//! "renderNotesPath": String, "durationSeconds": Number, "fps": Number,
//! "width": Number, "height": Number }`.
//!
//! **For `hyperframes`, `outputPath` is a directory.** The renderer treats
//! a directory holding one `index.html` as the project, so the exporter
//! writes `index.html` + `RENDER.md` inside it. A path naming an `.html`
//! file is refused rather than turned into `deck.html/index.html`.
//!
//! The deck exporters have been in the desktop app since `v0.8.3` but were
//! reachable only from its File menu, so an agent driving the editor over
//! MCP could build a deck and then had no way to hand it to anyone.
//!
//! **The output argument is `outputPath`, not `filePath`.** `filePath` is
//! reserved workspace-wide for "the `.de` document this call targets" and is
//! intercepted before dispatch (`mcp_serve/file_path.rs`); naming the
//! destination `filePath` would route the call at a document that does not
//! exist instead of writing a deck.
//!
//! Unlike `export_item` / `export_nodes` this tool always writes to disk
//! (a file, or the hyperframes directory) rather than returning base64. A deck is a multi-megabyte artifact and the
//! caller's goal is a shareable file; base64 stays the node-scoped answer.
//!
//! The write runs as an export job (#280, `export_job_tools`): `exportId`
//! and `wait` are optional, and the reply also names the job.

use std::collections::BTreeMap;
use std::path::PathBuf;

use de_editor_core::shared_state::SharedState;
use de_mcp::{McpTool, ToolErrorCode, ToolOutcome};

use crate::export_deck::{deck_files, names_an_html_file, DECK_FORMATS};
use crate::export_hyperframes::COMPOSITION_FILE;
use crate::export_jobs::journal::{JobKind, PlannedOutput};
use crate::export_jobs::ExportRequest;

pub struct ExportDeck {
    state: SharedState,
}

impl McpTool for ExportDeck {
    fn name(&self) -> &str {
        "export_deck"
    }

    fn call(&self, args: &BTreeMap<String, String>) -> ToolOutcome {
        let format = match args.get("format").map(|value| value.trim()) {
            Some(format) if !format.is_empty() => format,
            _ => {
                return ToolOutcome::Err(
                    ToolErrorCode::MissingArgument,
                    "format is required (pptx|html|pdf|hyperframes)".into(),
                );
            }
        };
        let output_path = match args.get("outputPath").map(|value| value.trim()) {
            Some(path) if !path.is_empty() => PathBuf::from(path),
            _ => {
                return ToolOutcome::Err(
                    ToolErrorCode::MissingArgument,
                    "outputPath is required — export_deck writes to disk (a file; a directory for hyperframes)".into(),
                );
            }
        };

        if !DECK_FORMATS.contains(&format) {
            return ToolOutcome::Err(
                ToolErrorCode::InvalidArgument,
                format!("unknown format {format:?}: must be one of pptx, html, pdf, hyperframes"),
            );
        }
        if format == "hyperframes" && names_an_html_file(&output_path) {
            return ToolOutcome::Err(
                ToolErrorCode::InvalidArgument,
                format!(
                    "outputPath for hyperframes is a directory: the composition is \
                     written as <outputPath>/{COMPOSITION_FILE}"
                ),
            );
        }
        // Plain names, from the absolute path: `.` has none of its own.
        let outputs: Vec<PlannedOutput> = std::path::absolute(&output_path)
            .map(|path| deck_files(format, &path))
            .unwrap_or_default()
            .iter()
            .filter_map(|file| file.file_name())
            .map(|name| {
                let file = name.to_string_lossy().into_owned();
                PlannedOutput {
                    id: file.clone(),
                    file,
                }
            })
            .collect();
        if outputs.is_empty() {
            return ToolOutcome::Err(
                ToolErrorCode::InvalidArgument,
                format!("outputPath {} names no file", output_path.display()),
            );
        }
        super::export_job_tools::run(
            args,
            ExportRequest {
                export_id: None,
                kind: JobKind::Deck,
                format: format.to_string(),
                output: output_path.clone(),
                scale: 1.0,
                time_ms: 0.0,
                outputs,
            },
            &self.state,
        )
    }
}

/// The tool on the request's shared state.
pub fn export_deck_shared(state: SharedState) -> ExportDeck {
    ExportDeck { state }
}

/// [`export_deck_shared`] on a copy of `state`.
#[cfg(test)]
pub fn export_deck_snapshot(state: &de_editor_core::EditorState) -> ExportDeck {
    export_deck_shared(SharedState::copied(state))
}

#[cfg(test)]
#[path = "export_deck_tool_tests.rs"]
mod tests;
