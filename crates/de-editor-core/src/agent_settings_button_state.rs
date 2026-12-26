//! Canonical pressed-state targets for the agent-settings modal.

/// `EditorUiState.pressed_button` target for plain settings-modal
/// buttons that use shared ghost button feedback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSettingsButton {
    Close,
    AddProvider,
    AddAcpAgent,
    BuiltinEdit(usize),
    BuiltinRemove(usize),
    BuiltinSaveDraft,
    BuiltinCancelDraft,
    AcpEdit(usize),
    AcpRemove(usize),
    AcpConnection(usize),
    AcpSaveDraft,
    AcpCancelDraft,
    /// Positional index into the visible quick-add preset rows.
    AcpAddPreset(usize),
    /// General page: the Language select.
    Language,
    /// General page: Update / Restart / Check now.
    Update,
    McpServer,
    McpClientConfigCopy,
    /// The built-in agent's server list.
    AgentMcp(crate::agent_mcp_servers::AgentMcpAction),
    ImageSearchTest,
    ImageGenAdd,
    ImageProfileHeader(usize),
    ImageProfileRemove(usize),
    ImageProfileProvider(usize),
    ImageProviderOption {
        index: usize,
        provider: crate::agent_settings::ImageGenProvider,
    },
    ImageProfileTest(usize),
}
