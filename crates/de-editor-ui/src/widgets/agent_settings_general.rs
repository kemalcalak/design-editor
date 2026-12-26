//! The General page of the Settings window (#402): Interface, Canvas, Agent
//! and Application, each a title over rows with one control. One table
//! ([`SECTIONS`]) lays the page out, so paint, hit-testing and the scroll
//! height walk the same rows.

use crate::widgets::agent_settings_controls::{
    button_width, number_rect, segment_at, select_rect, switch_rect, switch_target, CONTROL_H,
};
use crate::widgets::agent_settings_i18n::t as t_settings;
use crate::widgets::agent_settings_metrics::CONTENT_TAIL_PAD;
use crate::widgets::agent_settings_rows::{
    group_title_rect, row_control_rect, row_height, RowLines, GROUP_TITLE_BLOCK_H,
};
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::locale_picker::{LocalePicker, SelectHit};
use crate::{Point2D, Rect};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::editor_prefs::{AgentCursorSize, ChatTextSize, EditorSwitch};
use de_editor_core::editor_ui_state::{EditorUiState, ThemeMode, UpdateStatus};
use de_editor_core::{PencilCursorStyle, PencilSmoothing};
use de_i18n::Locale;

#[path = "agent_settings_general_paint.rs"]
mod paint;
pub(super) use paint::{paint_general_tab, paint_language_menu};

const LANGUAGE_W: f32 = 160.0;
const CURSOR_SWATCH: f32 = 32.0;
const CURSOR_SWATCH_GAP: f32 = 6.0;
const ROW_BUTTON_GAP: f32 = 12.0;

/// Host capability: the desktop drives the updater
/// (`de-host-desktop/src/update_check.rs`). A wasm build has none, so the
/// row and the sidebar's state are left out there.
pub(super) const AUTO_UPDATE_AVAILABLE: bool = !cfg!(target_arch = "wasm32");

/// Platforms with a published installer (`rust-release.yml`: macOS arm64,
/// Windows x64): the only ones that can update in place, so the only ones
/// that get the Update button (#111).
pub(crate) const IN_APP_UPDATE_AVAILABLE: bool = cfg!(any(
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "windows", target_arch = "x86_64")
));

/// Whether the host learns the system's light or dark mode: winit reports it
/// on macOS and Windows only, so "System" would do nothing elsewhere.
pub(crate) const SYSTEM_THEME_KNOWN: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// Appearance: what each segment is called and picks, and which one is on.
fn appearance_segments(ui: &EditorUiState, system_known: bool) -> Segments {
    let follows = system_known && ui.prefs.theme_follows_system;
    let now = (!follows).then(|| ui.effective_theme_mode());
    let choices = [
        ("settings.system.appearanceSystem", None),
        ("settings.system.appearanceLight", Some(ThemeMode::Light)),
        ("settings.system.appearanceDark", Some(ThemeMode::Dark)),
    ];
    let shown = &choices[usize::from(!system_known)..];
    Segments {
        labels: shown.iter().map(|(key, _)| t_settings(ui, key)).collect(),
        hits: shown
            .iter()
            .map(|(_, mode)| GeneralHit::SelectThemeMode(*mode))
            .collect(),
        active: shown.iter().position(|(_, mode)| *mode == now),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeneralHit {
    /// Light or dark; `None` follows the operating system.
    SelectThemeMode(Option<ThemeMode>),
    ToggleLanguageMenu,
    SelectDensity(ChromeDensity),
    ToggleEditorPref(EditorSwitch),
    FocusNudge {
        large: bool,
    },
    SelectPencilSmoothing(PencilSmoothing),
    ToggleLivePages,
    SelectChatTextSize(ChatTextSize),
    /// The silhouette the agent's cursor has on the canvas.
    SelectPencilCursor(PencilCursorStyle),
    SelectAgentCursorSize(AgentCursorSize),
    /// "Ask before destructive agent actions" (#398).
    ToggleConfirmAgentActions,
    ToggleAutoUpdate,
    /// Update (starts the download) or, once a build is staged, Restart.
    UpdateButton,
    /// Check now (#360): in the Update button's slot while no newer release
    /// is known.
    CheckUpdatesButton,
    ToggleExperimental,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GeneralRow {
    Appearance,
    Language,
    Density,
    Animations,
    WheelZooms,
    InvertWheelZoom,
    Nudge,
    PencilSmoothing,
    LivePages,
    ChatTextSize,
    AgentCursor,
    AgentCursorSize,
    AgentCursorName,
    ConfirmAgentActions,
    AutoUpdate,
    Experimental,
    Memory,
}

/// The page, top to bottom.
const SECTIONS: [(&str, &[GeneralRow]); 4] = [
    (
        "settings.general.interface",
        &[
            GeneralRow::Appearance,
            GeneralRow::Language,
            GeneralRow::Density,
            GeneralRow::Animations,
        ],
    ),
    (
        "settings.general.canvas",
        &[
            GeneralRow::WheelZooms,
            GeneralRow::InvertWheelZoom,
            GeneralRow::Nudge,
            GeneralRow::PencilSmoothing,
            GeneralRow::LivePages,
        ],
    ),
    (
        "settings.general.agent",
        &[
            GeneralRow::ChatTextSize,
            GeneralRow::AgentCursor,
            GeneralRow::AgentCursorSize,
            GeneralRow::AgentCursorName,
            GeneralRow::ConfirmAgentActions,
        ],
    ),
    (
        "settings.general.application",
        &[
            GeneralRow::AutoUpdate,
            GeneralRow::Experimental,
            GeneralRow::Memory,
        ],
    ),
];

impl GeneralRow {
    fn shown(self) -> bool {
        self != GeneralRow::AutoUpdate || AUTO_UPDATE_AVAILABLE
    }

    pub(super) fn label_key(self) -> &'static str {
        match self {
            GeneralRow::Appearance => "settings.system.appearance",
            GeneralRow::Language => "tooltip.topbar.language",
            GeneralRow::Density => "settings.system.density",
            GeneralRow::Animations => "settings.general.animations",
            GeneralRow::WheelZooms => "settings.general.wheelZooms",
            GeneralRow::InvertWheelZoom => "settings.general.invertZoom",
            GeneralRow::Nudge => "settings.general.nudge",
            GeneralRow::PencilSmoothing => "settings.system.pencilSmoothing",
            GeneralRow::LivePages => "settings.system.livePages",
            GeneralRow::ChatTextSize => "settings.general.chatTextSize",
            GeneralRow::AgentCursor => "settings.general.agentCursor",
            GeneralRow::AgentCursorSize => "settings.general.agentCursorSize",
            GeneralRow::AgentCursorName => "settings.general.agentCursorName",
            GeneralRow::ConfirmAgentActions => "settings.system.confirmAgentActions",
            GeneralRow::AutoUpdate => "agents.autoUpdate",
            GeneralRow::Experimental => "settings.experimental",
            GeneralRow::Memory => "settings.system.memory",
        }
    }

    /// The fixed description; Auto-update and Memory write their own second
    /// line.
    pub(super) fn desc_key(self) -> Option<&'static str> {
        match self {
            GeneralRow::Density => Some("settings.system.densityDesc"),
            GeneralRow::WheelZooms => Some("settings.general.wheelZoomsDesc"),
            GeneralRow::Nudge => Some("settings.general.nudgeDesc"),
            GeneralRow::LivePages => Some("settings.system.livePagesDesc"),
            GeneralRow::ConfirmAgentActions => Some("settings.system.confirmAgentActionsDesc"),
            GeneralRow::Experimental => Some("settings.experimentalDesc"),
            _ => None,
        }
    }

    pub(super) fn lines(self) -> RowLines {
        let own_line = matches!(self, GeneralRow::AutoUpdate | GeneralRow::Memory);
        if own_line || self.desc_key().is_some() {
            RowLines::Two
        } else {
            RowLines::One
        }
    }

    /// What the row's switch flips, and whether it is on.
    pub(super) fn switch(self, ui: &EditorUiState) -> Option<(GeneralHit, bool)> {
        let pref = |switch| Some((GeneralHit::ToggleEditorPref(switch), ui.prefs.is_on(switch)));
        let settings = &ui.agent_settings;
        match self {
            GeneralRow::Animations => pref(EditorSwitch::Animations),
            GeneralRow::WheelZooms => pref(EditorSwitch::WheelZooms),
            GeneralRow::InvertWheelZoom => pref(EditorSwitch::InvertWheelZoom),
            GeneralRow::AgentCursorName => pref(EditorSwitch::AgentCursorName),
            GeneralRow::LivePages => {
                Some((GeneralHit::ToggleLivePages, ui.browser_live.live_pages()))
            }
            GeneralRow::ConfirmAgentActions => Some((
                GeneralHit::ToggleConfirmAgentActions,
                settings.confirm_destructive_agent_actions,
            )),
            GeneralRow::AutoUpdate => {
                Some((GeneralHit::ToggleAutoUpdate, settings.auto_update_enabled))
            }
            GeneralRow::Experimental => Some((
                GeneralHit::ToggleExperimental,
                settings.experimental_features_enabled,
            )),
            _ => None,
        }
    }

    /// The row's segments: a label and what a press picks, and which one is
    /// on. Empty for a row without segments.
    pub(super) fn segments(self, ui: &EditorUiState) -> Segments {
        let t = |key| t_settings(ui, key);
        match self {
            GeneralRow::Appearance => appearance_segments(ui, SYSTEM_THEME_KNOWN),
            GeneralRow::Density => Segments {
                labels: vec![
                    t("settings.system.densityCompact"),
                    t("settings.system.densityComfortable"),
                ],
                hits: ChromeDensity::ALL.map(GeneralHit::SelectDensity).to_vec(),
                active: ChromeDensity::ALL
                    .iter()
                    .position(|density| *density == ui.chrome_density),
            },
            GeneralRow::PencilSmoothing => Segments {
                labels: vec![
                    t("settings.system.pencilSmoothingPrecise"),
                    t("settings.system.pencilSmoothingBalanced"),
                    t("settings.system.pencilSmoothingSmooth"),
                ],
                hits: PencilSmoothing::ALL
                    .map(GeneralHit::SelectPencilSmoothing)
                    .to_vec(),
                active: PencilSmoothing::ALL
                    .iter()
                    .position(|level| *level == ui.pencil_smoothing),
            },
            GeneralRow::ChatTextSize => Segments {
                labels: sizes(ui),
                hits: ChatTextSize::ALL
                    .map(GeneralHit::SelectChatTextSize)
                    .to_vec(),
                active: ChatTextSize::ALL
                    .iter()
                    .position(|size| *size == ui.prefs.chat_text_size),
            },
            GeneralRow::AgentCursorSize => Segments {
                labels: sizes(ui),
                hits: AgentCursorSize::ALL
                    .map(GeneralHit::SelectAgentCursorSize)
                    .to_vec(),
                active: AgentCursorSize::ALL
                    .iter()
                    .position(|size| *size == ui.prefs.agent_cursor_size),
            },
            _ => Segments::default(),
        }
    }
}

/// Small, Medium and Large, in the order both size enums list them.
fn sizes(ui: &EditorUiState) -> Vec<&'static str> {
    vec![
        t_settings(ui, "settings.general.sizeSmall"),
        t_settings(ui, "settings.general.sizeMedium"),
        t_settings(ui, "settings.general.sizeLarge"),
    ]
}

#[derive(Debug, Default)]
pub(super) struct Segments {
    pub labels: Vec<&'static str>,
    hits: Vec<GeneralHit>,
    pub active: Option<usize>,
}

/// One painted band of the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum GeneralItem {
    Title(&'static str),
    /// A row, and whether it is its section's last.
    Row(GeneralRow, bool),
}

/// The page's bands from `content`'s top.
pub(super) fn items(content: Rect) -> Vec<(GeneralItem, Rect)> {
    let mut y = content.origin.y;
    let mut out = Vec::new();
    for (title, rows) in SECTIONS {
        out.push((GeneralItem::Title(title), group_title_rect(content, y)));
        y += GROUP_TITLE_BLOCK_H;
        let shown: Vec<_> = rows.iter().filter(|row| row.shown()).collect();
        for (index, row) in shown.iter().enumerate() {
            let h = row_height(row.lines());
            let rect = Rect::xywh(content.origin.x, y, content.size.x, h);
            out.push((GeneralItem::Row(**row, index + 1 == shown.len()), rect));
            y += h;
        }
    }
    out
}

pub(super) fn row_rect(content: Rect, row: GeneralRow) -> Rect {
    items(content)
        .into_iter()
        .find(|(item, _)| matches!(item, GeneralItem::Row(at, _) if *at == row))
        .map_or(Rect::ZERO, |(_, rect)| rect)
}

pub(super) fn content_height(content: Rect) -> f32 {
    let end = items(content)
        .last()
        .map_or(0.0, |(_, rect)| rect.origin.y + rect.size.y);
    end - content.origin.y + CONTENT_TAIL_PAD
}

/// The field of an arrow-key step: the plain one, then the Shift one.
pub(super) fn nudge_rect(content: Rect, large: bool) -> Rect {
    number_rect(row_rect(content, GeneralRow::Nudge), usize::from(large), 2)
}

fn language_select_rect(row: Rect) -> Rect {
    select_rect(row, LANGUAGE_W)
}

/// Where the open Language list hangs from, on screen.
fn language_anchor(content: Rect, scroll: f32) -> Rect {
    let mut rect = language_select_rect(row_rect(content, GeneralRow::Language));
    rect.origin.y += 4.0 - scroll;
    rect
}

fn language_picker(ui: &EditorUiState) -> LocalePicker {
    LocalePicker {
        state: ui.agent_settings.language_menu.clone(),
        ..LocalePicker::for_editor_ui(ui)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LanguageMenuHit {
    Row(Locale),
    Inside,
    Outside,
}

/// What `point` (on screen) meets of the open Language list. The list stays
/// inside the window.
pub(super) fn language_menu_hit(
    ui: &EditorUiState,
    panel: Rect,
    content: Rect,
    scroll: f32,
    point: Point2D,
) -> LanguageMenuHit {
    let anchor = language_anchor(content, scroll);
    match language_picker(ui).hit_select(anchor, panel, point) {
        SelectHit::Row(index) => {
            LocalePicker::locale_at(index).map_or(LanguageMenuHit::Inside, LanguageMenuHit::Row)
        }
        SelectHit::Inside => LanguageMenuHit::Inside,
        SelectHit::Outside => LanguageMenuHit::Outside,
    }
}

/// Swatch `index` of the agent's cursor styles.
fn cursor_swatch_rect(row: Rect, index: usize) -> Rect {
    let count = PencilCursorStyle::ALL.len() as f32;
    let width = count * CURSOR_SWATCH + (count - 1.0) * CURSOR_SWATCH_GAP;
    let group = row_control_rect(row, width, CURSOR_SWATCH);
    Rect::xywh(
        group.origin.x + index as f32 * (CURSOR_SWATCH + CURSOR_SWATCH_GAP),
        group.origin.y,
        CURSOR_SWATCH,
        CURSOR_SWATCH,
    )
}

/// The button left of the Auto-update switch, if any: its label and hit.
/// Check now runs the release probe on every desktop platform, so it does
/// not need the in-app installer the Update button does.
fn update_button(ui: &EditorUiState) -> Option<(&'static str, GeneralHit)> {
    if !AUTO_UPDATE_AVAILABLE {
        None
    } else if IN_APP_UPDATE_AVAILABLE && ui.update_button_version().is_some() {
        let key = if ui.update_staged() {
            "settings.system.restartButton"
        } else {
            "settings.system.updateButton"
        };
        Some((t_settings(ui, key), GeneralHit::UpdateButton))
    } else if ui.can_check_for_update() {
        Some((
            t_settings(ui, "settings.system.checkButton"),
            GeneralHit::CheckUpdatesButton,
        ))
    } else {
        None
    }
}

fn update_button_rect(row: Rect, widths: &mut LabelWidths<'_>, label: &str) -> Rect {
    let switch = switch_rect(row);
    let width = button_width(widths, label, false);
    Rect::xywh(
        switch.origin.x - ROW_BUTTON_GAP - width,
        row.origin.y + (row.size.y - CONTROL_H) / 2.0,
        width,
        CONTROL_H,
    )
}

/// What the update check last said, in one phrase.
pub(super) fn update_status_text(ui: &EditorUiState) -> String {
    let key = match &ui.update_status {
        UpdateStatus::Idle => "settings.system.idle",
        UpdateStatus::Checking => "settings.system.checking",
        UpdateStatus::UpToDate => "settings.system.upToDate",
        UpdateStatus::Available { version } => {
            let label = t_settings(ui, "settings.system.updateAvailable");
            return format!("{label}: {version}");
        }
        UpdateStatus::Error => "settings.system.errorStatus",
    };
    t_settings(ui, key).to_string()
}

pub(super) fn hit_test(content: Rect, ui: &EditorUiState, scrolled: Point2D) -> GeneralHit {
    let Some((row, rect)) = items(content)
        .into_iter()
        .find_map(|(item, rect)| match item {
            GeneralItem::Row(row, _) if rect.contains(scrolled) => Some((row, rect)),
            _ => None,
        })
    else {
        return GeneralHit::None;
    };
    if let Some((hit, _)) = row.switch(ui) {
        if switch_target(switch_rect(rect)).contains(scrolled) {
            return hit;
        }
    }
    let segments = row.segments(ui);
    if let Some(index) = segment_at(rect, &segments.labels, scrolled) {
        return segments.hits[index];
    }
    match row {
        GeneralRow::Language if language_select_rect(rect).contains(scrolled) => {
            GeneralHit::ToggleLanguageMenu
        }
        GeneralRow::Nudge => [false, true]
            .into_iter()
            .find(|large| number_rect(rect, usize::from(*large), 2).contains(scrolled))
            .map_or(GeneralHit::None, |large| GeneralHit::FocusNudge { large }),
        GeneralRow::AgentCursor => (0..PencilCursorStyle::ALL.len())
            .find(|index| cursor_swatch_rect(rect, *index).contains(scrolled))
            .map_or(GeneralHit::None, |index| {
                GeneralHit::SelectPencilCursor(PencilCursorStyle::ALL[index])
            }),
        GeneralRow::AutoUpdate => match update_button(ui) {
            Some((label, hit))
                if update_button_rect(rect, &mut LabelWidths::cached(), label)
                    .contains(scrolled) =>
            {
                hit
            }
            _ => GeneralHit::None,
        },
        _ => GeneralHit::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that cannot learn the system's mode offers no "System", and a
    /// preference carried over from one that can still reads as a choice.
    #[test]
    fn system_is_offered_only_where_the_host_knows_it() {
        let mut ui = EditorUiState {
            theme_mode: ThemeMode::Light,
            ..Default::default()
        };
        ui.prefs.theme_follows_system = true;
        let known = appearance_segments(&ui, true);
        assert_eq!((known.labels.len(), known.active), (3, Some(0)));
        let unknown = appearance_segments(&ui, false);
        assert_eq!((unknown.labels.len(), unknown.active), (2, Some(0)));
        let light = GeneralHit::SelectThemeMode(Some(ThemeMode::Light));
        assert_eq!(unknown.hits[0], light);
    }
}
