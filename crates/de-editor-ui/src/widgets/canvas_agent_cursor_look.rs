//! How the user has the canvas's agent cursor drawn (Settings > General).

/// How the user wants the agents' cursors (Settings ▸ General).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AgentCursorLook {
    pub style: de_editor_core::PencilCursorStyle,
    pub size: de_editor_core::editor_prefs::AgentCursorSize,
    pub show_name: bool,
    /// Animations are off: it stands where the work is, without flying,
    /// swaying or a breathing border.
    pub still: bool,
}

impl Default for AgentCursorLook {
    fn default() -> Self {
        Self {
            style: Default::default(),
            size: Default::default(),
            show_name: true,
            still: false,
        }
    }
}

impl AgentCursorLook {
    pub(crate) fn of(ui: &de_editor_core::EditorUiState) -> Self {
        Self {
            style: ui.pencil_cursor_style,
            size: ui.prefs.agent_cursor_size,
            show_name: ui.prefs.agent_cursor_name,
            still: !ui.prefs.animations,
        }
    }
}
