//! What a press on the floating editor chrome resolved to.
//!
//! The editor has no title bar (#30): the file pill floats at the canvas
//! top-left and the action group at its top-right. Both widgets hit-test
//! into this one enum so the shared press flow and the hover state treat
//! them as a single chrome family; the panel toggle (#86) joins them.

/// A hit on the file pill or the canvas action group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeHit {
    /// File pill logo — return to the Home surface.
    Home,
    /// File pill name — toggle the file menu.
    ToggleFileMenu,
    /// File pill page name — toggle the list of pages.
    TogglePageMenu,
    /// File pill unsaved dot — save the document (Cmd+S).
    Save,
    /// `</>` — flip the right panel between Design and Code.
    ToggleCodeView,
    /// Play / Stop — enter / exit canvas Preview (Play) mode.
    TogglePreview,
    /// Download — toggle the scenario-aware export quick menu.
    OpenExportMenu,
    /// Export — open the export dialog.
    OpenExportDialog,
    /// Agent / MCP button — open the Agents & MCP settings.
    OpenAgentSettings,
    /// The panel toggle (#86) — open / close the left card.
    TogglePanel,
}

impl ChromeHit {
    /// The state-layer twin stored on `EditorUiState.chrome_button_hover`.
    pub fn button(self) -> de_editor_core::ChromeButton {
        use de_editor_core::ChromeButton as B;
        match self {
            Self::Home => B::Home,
            Self::ToggleFileMenu => B::ToggleFileMenu,
            Self::TogglePageMenu => B::TogglePageMenu,
            Self::Save => B::Save,
            Self::ToggleCodeView => B::ToggleCodeView,
            Self::TogglePreview => B::TogglePreview,
            Self::OpenExportMenu => B::OpenExportMenu,
            Self::OpenExportDialog => B::OpenExportDialog,
            Self::OpenAgentSettings => B::OpenAgentSettings,
            Self::TogglePanel => B::TogglePanel,
        }
    }
}
