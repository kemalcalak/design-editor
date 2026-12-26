use crate::theme::Theme;
use crate::widgets::agent_settings_fonts::{self, FontsHit};
use crate::widgets::agent_settings_general::{self, GeneralHit};
use crate::widgets::agent_settings_i18n::t as t_settings;
use crate::widgets::agent_settings_images::{self, ImagesHit};
use crate::widgets::agent_settings_mcp::{self, McpHit};
use crate::widgets::agent_settings_panel_geometry::{close_rect, content_rect, tab_i18n_label};
use crate::widgets::agent_settings_shortcuts;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::{PaintCx, Widget, WidgetId};
use crate::{Point2D, Rect};
use de_editor_core::agent_settings::{
    AcpAgentField, AgentProvider, AgentSettings, AgentSettingsTab, BuiltinAgentField,
    ImageGenField, ImageSearchField, McpCli,
};
use de_editor_core::editor_prefs::{AgentCursorSize, EditorSwitch};
use de_editor_core::editor_ui_state::EditorUiState;
use de_editor_core::BuiltinAgentPresetKey;
use de_editor_core::EditorState;
use de_editor_core::{AgentSettingsButton, ButtonPressTarget};

/// Floor for the shrink-to-fit clamp: below this the sidebar and the rows
/// stop being readable, so the window overflows a tiny viewport instead of
/// collapsing.
const PANEL_MIN_WIDTH: f32 = 620.0;
const PANEL_MIN_HEIGHT: f32 = 420.0;
/// Breathing room kept between the window and the viewport edges.
const VIEWPORT_MARGIN_X: f32 = 32.0;
const VIEWPORT_MARGIN_BOTTOM: f32 = 48.0;

use crate::widgets::agent_settings_metrics as metrics;
use crate::widgets::chrome_density;

pub(super) const PANEL_RADIUS: f32 = 14.0;
pub(super) const PAD: f32 = metrics::CONTENT_PAD_X;
pub(super) const CONTENT_BOTTOM_PAD: f32 = metrics::CONTENT_PAD_BOTTOM;
/// The sidebar's width, and the band its "Settings" title stands in.
pub(super) const NAV_W: f32 = 200.0;
pub(super) const NAV_TITLE_H: f32 = 50.0;
pub(super) const NAV_ITEM_GAP: f32 = 2.0;
/// The page title's band; the page scrolls below it.
pub(super) const HEADER_HEIGHT: f32 = 48.0;
pub(super) const CONTENT_TAIL_PAD: f32 = metrics::CONTENT_TAIL_PAD;

/// Height of a sidebar row.
pub(super) fn nav_item_h() -> f32 {
    chrome_density::metrics().settings_nav_row_height
}

/// Scrollable body viewport inside `panel`: everything below the page title,
/// inset by the window's content padding. Exported so hosts and their tests
/// read the body geometry from its one definition.
pub fn content_viewport(panel: Rect) -> Rect {
    content_rect(panel)
}

/// Close button rect in the header band, exported alongside
/// [`content_viewport`] so hosts and their tests target it by geometry
/// rather than by a copied offset.
pub fn close_button_rect(panel: Rect) -> Rect {
    close_rect(panel)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSettingsPanelMode {
    Full,
    WebBuiltinOnly,
    McpOnly,
}

impl AgentSettingsPanelMode {
    fn visible_tabs(self) -> &'static [AgentSettingsTab] {
        match self {
            AgentSettingsPanelMode::Full => &AgentSettingsTab::ALL,
            AgentSettingsPanelMode::WebBuiltinOnly => &[
                AgentSettingsTab::General,
                AgentSettingsTab::Agents,
                AgentSettingsTab::Images,
                AgentSettingsTab::Fonts,
            ],
            AgentSettingsPanelMode::McpOnly => &[AgentSettingsTab::Mcp],
        }
    }

    fn active_tab(self, settings: &AgentSettings) -> AgentSettingsTab {
        if self.visible_tabs().contains(&settings.tab) {
            settings.tab
        } else {
            self.visible_tabs()[0]
        }
    }

    /// Whether the Agents tab lists the agents on this machine — the CLI
    /// agents, the ACP agents and "Add ACP agent" — and their detail panes.
    ///
    /// Paint, hit-test, hover, and the content-height walk all read this
    /// one predicate so a hidden block leaves no live hit rect behind it.
    fn shows_external_agents(self) -> bool {
        self == AgentSettingsPanelMode::Full
    }
}

fn mode_for_ui(ui: &EditorUiState, base: AgentSettingsPanelMode) -> AgentSettingsPanelMode {
    if ui.embed == de_editor_core::EmbedHost::VsCode {
        AgentSettingsPanelMode::McpOnly
    } else {
        base
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSettingsHit {
    Close,
    SelectTab(AgentSettingsTab),
    Connect(AgentProvider),
    /// "Add custom endpoint": a draft on the Custom preset.
    AddProvider,
    /// Agents tab list rows (#26).
    SelectBuiltinEntry(usize),
    /// A featured preset not set up yet: a draft on that preset.
    SelectApiPreset(BuiltinAgentPresetKey),
    SelectCliEntry(AgentProvider),
    SelectAcpEntry(usize),
    ToggleApiKeyReveal,
    /// Force a catalog refresh for a saved provider or the draft.
    FetchBuiltinModels(Option<usize>),
    /// Probe a CLI agent again without disconnecting it first.
    RecheckProvider(AgentProvider),
    /// Copy a missing CLI agent's install command (#304).
    CopyCliInstall(AgentProvider),
    /// Copy a missing ACP preset's install command: a saved agent by
    /// index, or the draft (`None`) — like `ToggleAcpConnected` /
    /// `SaveAcpAgentDraft`.
    CopyAcpInstall(Option<usize>),
    /// Tick or untick a CLI agent's model — positional over the agent's
    /// discovered models for the same frame.
    ToggleCliModel {
        provider: AgentProvider,
        row: usize,
    },
    /// Fill the ACP draft from a preset (`None` = Custom).
    SelectAcpPreset(Option<usize>),
    SetAcpConnection {
        index: Option<usize>,
        kind: de_editor_core::agent_settings::AcpConnectionType,
    },
    FocusBuiltinAgent {
        index: usize,
        field: BuiltinAgentField,
    },
    FocusBuiltinAgentDraft(BuiltinAgentField),
    ToggleBuiltinAgentKind(usize),
    ToggleBuiltinAgentDraftKind,
    ToggleBuiltinAgentPresetMenu(Option<usize>),
    SelectBuiltinAgentPreset {
        index: Option<usize>,
        preset: BuiltinAgentPresetKey,
    },
    /// Model checklist row pressed — positional index into the pane's
    /// rows (saved models, then the catalog's others), resolved to the
    /// model id by the press arm so this enum stays `Copy`.
    ToggleBuiltinModel {
        index: Option<usize>,
        row: usize,
    },
    SaveBuiltinAgentDraft,
    /// Commit the focused field of a saved provider and refresh its catalog.
    SaveBuiltinAgentEditing(usize),
    CancelBuiltinAgentDraft,
    ToggleBuiltinAgentEnabled(usize),
    RemoveBuiltinAgent(usize),
    AddAcpAgent,
    FocusAcpAgent {
        index: usize,
        field: AcpAgentField,
    },
    FocusAcpAgentDraft(AcpAgentField),
    SaveAcpAgentDraft,
    CancelAcpAgentDraft,
    RemoveAcpAgent(usize),
    ToggleAcpConnected(usize),
    ToggleMcpServer,
    ToggleMcpCli(McpCli),
    CopyMcpClientConfig,
    /// Expand / collapse an MCP agent row's manual snippet.
    ExpandMcpCli(McpCli),
    CopyMcpSnippet(McpCli),
    ToggleMcpShowAll,
    /// The servers the built-in agent can use.
    AgentMcp(de_editor_core::agent_mcp_servers::AgentMcpAction),
    ToggleImagesAdvanced,
    FocusSearchField(ImageSearchField),
    OpenImageRegisterLink,
    TestImageSearch,
    AddGenConfig,
    ToggleGenConfigEditor(usize),
    SetActiveGenConfig(usize),
    RemoveGenConfig(usize),
    TestGenConfig(usize),
    ToggleGenProviderMenu(usize),
    SelectGenProvider {
        index: usize,
        provider: de_editor_core::agent_settings::ImageGenProvider,
    },
    FocusGenConfig {
        index: usize,
        field: ImageGenField,
    },
    Fonts(FontsHit),
    ToggleAutoUpdate,
    /// General page Update / Restart button (#111).
    UpdateButton,
    /// General page Check now button (#360).
    CheckUpdatesButton,
    ToggleExperimental,
    /// Light or dark; `None` follows the operating system.
    SelectThemeMode(Option<de_editor_core::editor_ui_state::ThemeMode>),
    /// General page Language select: open or close its list.
    ToggleLanguageMenu,
    SelectLanguage(de_i18n::Locale),
    /// A switch over one of the editor's own preferences (#402).
    ToggleEditorPref(EditorSwitch),
    /// An arrow-key step field.
    FocusNudge {
        large: bool,
    },
    SelectAgentCursorSize(AgentCursorSize),
    SelectChatTextSize(de_editor_core::editor_prefs::ChatTextSize),
    /// General page Density segment (#402).
    SelectDensity(de_editor_core::chrome_metrics::ChromeDensity),
    SelectPencilCursor(de_editor_core::PencilCursorStyle),
    /// General page Pencil smoothing segment (#88).
    SelectPencilSmoothing(de_editor_core::PencilSmoothing),
    /// General page Live pages switch (#324).
    ToggleLivePages,
    /// General page "Ask before destructive agent actions" (#398).
    ToggleConfirmAgentActions,
    FocusMcpPort,
    /// A press on the frame of an open menu: nothing happens, it stays open.
    MenuInside,
    Outside,
    Inside,
}

/// What dims the editor behind the window: the canvas's own tone, so a
/// light editor stays light.
pub fn window_scrim(theme: &Theme) -> crate::Color {
    let rgb = if theme.card.r > 0.5 {
        [0xD3, 0xD5, 0xDC]
    } else {
        [0x0D, 0x0E, 0x11]
    };
    let [r, g, b] = rgb.map(|v: u8| f32::from(v) / 255.0);
    crate::Color { r, g, b, a: 0.66 }
}

pub struct AgentSettingsPanel<'a> {
    pub id: WidgetId,
    pub theme: Theme,
    pub settings: AgentSettings,
    pub now_ms: u64,
    mode: AgentSettingsPanelMode,
    ui: &'a EditorUiState,
    /// CLI agents' discovered models, for their checklists.
    discovered: &'a [de_editor_core::ModelEntry],
}

impl<'a> AgentSettingsPanel<'a> {
    pub fn for_editor(state: &'a EditorState) -> Self {
        Self::for_editor_at(state, 0)
    }

    pub fn for_editor_at(state: &'a EditorState, now_ms: u64) -> Self {
        Self {
            id: WidgetId::new(5200),
            theme: crate::widgets::home_surface::chrome_theme(
                state.editor_ui.effective_theme_mode(),
            ),
            settings: state.editor_ui.agent_settings.clone(),
            now_ms,
            mode: mode_for_ui(&state.editor_ui, AgentSettingsPanelMode::Full),
            ui: &state.editor_ui,
            discovered: &state.chat.discovered_models,
        }
    }

    pub fn for_web_editor(state: &'a EditorState) -> Self {
        Self::for_web_editor_at(state, 0)
    }

    pub fn for_web_editor_at(state: &'a EditorState, now_ms: u64) -> Self {
        Self {
            id: WidgetId::new(5200),
            theme: crate::widgets::home_surface::chrome_theme(
                state.editor_ui.effective_theme_mode(),
            ),
            settings: state.editor_ui.agent_settings.clone(),
            now_ms,
            mode: mode_for_ui(&state.editor_ui, AgentSettingsPanelMode::WebBuiltinOnly),
            ui: &state.editor_ui,
            discovered: &state.chat.discovered_models,
        }
    }

    /// Lay out for the density the user chose until the scope drops. Every
    /// method here that takes or returns geometry enters it first.
    fn density(&self) -> chrome_density::DensityScope {
        chrome_density::enter(self.ui.chrome_density)
    }

    /// Centred window rect, clamped to the viewport. Width and height both
    /// shrink below their ceiling when the app window is small.
    pub fn rect(&self, viewport_w: f32, viewport_h: f32) -> Rect {
        let m = self.ui.chrome_density.metrics();
        let top_limit = crate::widgets::WINDOW_STRIP_H + 8.0;
        let w = m
            .settings_width
            .min(viewport_w - VIEWPORT_MARGIN_X * 2.0)
            .max(PANEL_MIN_WIDTH);
        let h = m
            .settings_height
            .min(viewport_h - crate::widgets::WINDOW_STRIP_H - VIEWPORT_MARGIN_BOTTOM)
            .max(PANEL_MIN_HEIGHT);
        let x = ((viewport_w - w) / 2.0).max(8.0);
        let y = ((viewport_h - h) / 2.0).max(top_limit);
        Rect::xywh(x, y, w, h)
    }

    /// Resolved window geometry shared by paint, hit-testing, scrolling, and
    /// host gesture code.
    pub fn resolved_layout(&self, panel: Rect) -> AgentSettingsLayout {
        let _density = self.density();
        AgentSettingsLayout::resolve(panel, self.navigation_tabs().len())
    }

    pub fn resolved_content_viewport(&self, panel: Rect) -> Rect {
        content_rect(panel)
    }

    pub fn max_scroll(&self, panel: Rect) -> f32 {
        let content = self.resolved_content_viewport(panel);
        (self.content_height_at(content.size.x) - content.size.y).max(0.0)
    }

    pub fn effective_scroll(&self, panel: Rect) -> f32 {
        self.settings
            .scroll_y
            .offset
            .clamp(0.0, self.max_scroll(panel))
    }

    pub fn navigation_tabs(&self) -> &'static [AgentSettingsTab] {
        self.mode.visible_tabs()
    }

    pub fn active_tab(&self) -> AgentSettingsTab {
        self.mode.active_tab(&self.settings)
    }

    /// The Agents tab body for this frame.
    pub(crate) fn agents_tab(&self) -> crate::widgets::agent_settings_agents::AgentsTab<'_> {
        crate::widgets::agent_settings_agents::AgentsTab {
            settings: &self.settings,
            ui: self.ui,
            discovered: self.discovered,
            external: self.mode.shows_external_agents(),
        }
    }
}

mod hit_test;
mod layout;
mod paint;
mod tabs;

pub use layout::AgentSettingsLayout;
