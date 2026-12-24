//! Writing the active page's boards as a deck in any format, with the
//! summary the MCP `export_deck` tool answers.

use std::path::{Path, PathBuf};

use de_editor_core::EditorState;

use crate::export::ExportError;
use crate::export_html::export_deck_html;
use crate::export_hyperframes::{
    export_deck_hyperframes, HyperframesExport, COMPOSITION_FILE, FPS, RENDER_NOTES_FILE,
    TICKS_PER_SECOND,
};
use crate::export_pdf::export_deck_pdf;
use crate::export_pptx::export_deck_pptx;

/// The formats [`write_deck`] takes.
pub const DECK_FORMATS: [&str; 4] = ["pptx", "html", "pdf", "hyperframes"];

/// The files a deck of `format` at `path` consists of.
pub fn deck_files(format: &str, path: &Path) -> Vec<PathBuf> {
    match format {
        "hyperframes" => vec![path.join(COMPOSITION_FILE), path.join(RENDER_NOTES_FILE)],
        _ => vec![path.to_path_buf()],
    }
}

/// Write the deck and describe it. `format` is one of [`DECK_FORMATS`].
pub fn write_deck(
    state: &EditorState,
    format: &str,
    path: &Path,
) -> Result<serde_json::Value, ExportError> {
    match format {
        "pptx" => {
            let summary = export_deck_pptx(state, path)?;
            let structured = (summary.structured_nodes, summary.raster_fallbacks);
            let mut result = deck_result("pptx", path, summary.slides, Some(structured));
            if !summary.warnings.is_empty() {
                result["warnings"] = summary.warnings.into();
            }
            Ok(result)
        }
        "html" => {
            let summary = export_deck_html(state, path)?;
            let structured = (summary.structured_nodes, summary.raster_fallbacks);
            Ok(deck_result("html", path, summary.slides, Some(structured)))
        }
        "hyperframes" => {
            let written = export_deck_hyperframes(state, path)?;
            Ok(hyperframes_result(path, &written))
        }
        // The PDF writer reports success by returning, not by counting:
        // its slide total is the board count it just walked.
        _ => {
            export_deck_pdf(state, path)?;
            let slides = de_editor_core::preview_slideshow::active_page_boards(state).len();
            Ok(deck_result("pdf", path, slides, None))
        }
    }
}

fn deck_result(
    format: &str,
    path: &Path,
    slides: usize,
    structured: Option<(usize, usize)>,
) -> serde_json::Value {
    let mut result = serde_json::json!({
        "format": format,
        "path": de_util::display_path::display_path(path),
        "slides": slides,
    });
    // The PDF writer reports no structural split, so those keys are absent
    // rather than zero — a zero would claim every node rasterized.
    if let Some((structured_nodes, raster_fallbacks)) = structured {
        result["structuredNodes"] = structured_nodes.into();
        result["rasterFallbacks"] = raster_fallbacks.into();
    }
    result
}

/// The deck summary plus where the composition landed and how long it
/// runs, so the caller can hand `path` straight to `hyperframes render`.
fn hyperframes_result(dir: &Path, written: &HyperframesExport) -> serde_json::Value {
    let composition = &written.composition;
    let mut result = deck_result(
        "hyperframes",
        dir,
        composition.scenes,
        Some((composition.structured_nodes, composition.raster_fallbacks)),
    );
    result["compositionPath"] =
        de_util::display_path::display_path(&written.composition_path).into();
    result["renderNotesPath"] =
        de_util::display_path::display_path(&written.render_notes_path).into();
    // From the integer tick count in f64, not `total_seconds()`: an f32
    // 6.6 widens to 6.599999904632568 on the wire.
    result["durationSeconds"] =
        (f64::from(composition.total_ticks) / f64::from(TICKS_PER_SECOND)).into();
    result["fps"] = FPS.into();
    result["width"] = composition.width.into();
    result["height"] = composition.height.into();
    result
}

/// Whether `path` names an HTML file rather than a directory.
pub fn names_an_html_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deck_result_paths_drop_the_windows_verbatim_prefix() {
        let result = deck_result("pptx", Path::new(r"\\?\C:\x\deck.pptx"), 3, None);
        assert_eq!(result["path"], r"C:\x\deck.pptx");
    }
}
