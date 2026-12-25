//! State-layer mirror of the editor chrome's hit-test enum.
//!
//! `ChromeButton` mirrors `de_editor_ui::widgets::ChromeHit` so the host
//! can record which floating chrome button (the file pill and the
//! canvas action group) the cursor is over on
//! `EditorUiState.chrome_button_hover` without `de-editor-core`
//! depending on the widget crate (keeps the crate wasm32-clean, same
//! discipline as `toolbar_state::ToolbarHover`).

/// Which chrome button the cursor is over. `None` on
/// `EditorUiState.chrome_button_hover` = no hover wash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeButton {
    /// File pill logo — returns to the Home surface.
    Home,
    /// File pill name — toggles the file menu.
    ToggleFileMenu,
    /// File pill page name — toggles the list of pages.
    TogglePageMenu,
    /// File pill unsaved dot — saves the document.
    Save,
    /// `</>` — flips the right panel between Design and Code.
    ToggleCodeView,
    /// Play / Stop — enters / exits canvas Preview (Play) mode.
    TogglePreview,
    /// Download — opens the scenario-aware export quick menu.
    OpenExportMenu,
    /// Export — opens the export dialog.
    OpenExportDialog,
    /// The agent / MCP button — opens the Agents & MCP settings.
    OpenAgentSettings,
    /// The panel toggle on the tool rail — opens / closes the left card.
    TogglePanel,
}
