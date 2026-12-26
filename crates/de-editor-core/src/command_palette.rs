//! Command palette and find layers (#395).
//!
//! One keyboard-first modal with two modes. **Commands** (Cmd+K / Cmd+/)
//! ranks every editor command (with its chord), the document's pages,
//! components (insert as an instance), variables and recent files against
//! what is typed, in groups (#402): the group with the best match leads.
//! The last row hands what was typed to the agent's composer. **Find layers** (Cmd+F) searches every page with
//! [`crate::find_layers`]: Enter selects and frames the highlighted match,
//! Shift+Enter selects every match on its page, and Tab moves to a replace
//! field whose Enter rewrites the matched text.
//!
//! This module owns the state and every transition; hosts hit-test and
//! paint it (`de_editor_ui::widgets::command_palette_panel`) and carry out
//! the [`PaletteOutcome`] an activation returns.

pub mod commands;
pub mod fuzzy;
mod keys;
mod rows;

use std::borrow::Cow;

use jian_core::scroll::ScrollState;
use jian_core::text_input::TextInputState;

use crate::chrome_metrics::ChromeMetrics;
use crate::find_layers::{FindQuery, LayerMatch};
use crate::{EditorState, NodeId};

pub use commands::PaletteCommand;
pub use keys::{
    command_palette_activate, command_palette_ask_agent, command_palette_backspace,
    command_palette_caret, command_palette_escape, command_palette_move, command_palette_paste,
    command_palette_select_all, command_palette_tab, command_palette_text,
};

/// The list's own padding.
pub const LIST_PAD_TOP: f32 = 2.0;
pub const LIST_PAD_BOTTOM: f32 = 8.0;
/// Rows and captions on show before the list scrolls.
const VISIBLE_ROWS: f32 = 10.0;
const VISIBLE_CAPTIONS: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    Commands,
    FindLayers,
}

/// Which input owns the keyboard (find mode has two).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteField {
    Query,
    Replace,
}

/// What a row of the Commands mode is listed under. The order is the one
/// they are listed in while nothing is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PaletteGroup {
    Selection,
    Insert,
    View,
    Edit,
    File,
    Agent,
}

impl PaletteGroup {
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Selection => "palette.group.selection",
            Self::Insert => "palette.group.insert",
            Self::View => "menu.view",
            Self::Edit => "menu.edit",
            Self::File => "menu.file",
            Self::Agent => "palette.group.agent",
        }
    }
}

/// What a row stands for.
#[derive(Debug, Clone, PartialEq)]
pub enum PaletteItem {
    Command(PaletteCommand),
    Page(usize),
    Component(NodeId),
    Variable(String),
    RecentFile(usize),
    Layer(LayerMatch),
    /// Hand this request to the agent's composer.
    AskAgent(String),
}

/// One result row. Labels are resolved when the results are built, so
/// painting a row never allocates.
#[derive(Debug, Clone, PartialEq)]
pub struct PaletteRow {
    pub item: PaletteItem,
    /// `None` in find mode, whose results are one list.
    pub group: Option<PaletteGroup>,
    pub label: Cow<'static, str>,
    /// Muted text after the label (a text match's content, a file's folder).
    pub secondary: Cow<'static, str>,
    /// Right-aligned: a command's chord, a match's page.
    pub trailing: Cow<'static, str>,
    pub score: u32,
}

/// The pointer is over …
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteHover {
    Row(usize),
    ReplaceAll,
}

/// The open palette.
#[derive(Debug, Clone)]
pub struct CommandPaletteState {
    pub mode: PaletteMode,
    pub input: TextInputState,
    pub replace: TextInputState,
    pub field: PaletteField,
    pub rows: Vec<PaletteRow>,
    /// Group captions over the row at each index, that row's own included;
    /// one more entry than rows. Counted when the rows change, so placing a
    /// row costs the same wherever it is.
    captions: Vec<u32>,
    pub highlighted: usize,
    pub scroll: ScrollState,
    pub hover: Option<PaletteHover>,
    /// Footer line, formatted when the results change (`12 matches on 3
    /// pages`, `Replaced in 4 layers`).
    pub summary: String,
    /// Find mode: the parsed query the rows came from.
    pub query: FindQuery,
}

impl CommandPaletteState {
    fn new(mode: PaletteMode) -> Self {
        Self {
            mode,
            input: TextInputState::default(),
            replace: TextInputState::default(),
            field: PaletteField::Query,
            rows: Vec::new(),
            captions: vec![0],
            highlighted: 0,
            scroll: ScrollState::default(),
            hover: None,
            summary: String::new(),
            query: FindQuery::default(),
        }
    }

    /// The input that owns the keyboard.
    pub fn active_input(&self) -> &TextInputState {
        match self.field {
            PaletteField::Query => &self.input,
            PaletteField::Replace => &self.replace,
        }
    }

    pub fn active_input_mut(&mut self) -> &mut TextInputState {
        match self.field {
            PaletteField::Query => &mut self.input,
            PaletteField::Replace => &mut self.replace,
        }
    }

    /// Whether row `index` is the first of its group: its caption is drawn
    /// over it.
    pub fn starts_group(&self, index: usize) -> bool {
        let group = |i: usize| self.rows.get(i).and_then(|row| row.group);
        group(index).is_some() && (index == 0 || group(index - 1) != group(index))
    }

    fn count_captions(&mut self) {
        let mut above = 0;
        self.captions = (0..=self.rows.len())
            .map(|index| {
                above += u32::from(self.starts_group(index));
                above
            })
            .collect();
    }

    /// Top of row `index` in the unscrolled list; `rows.len()` gives the end
    /// of the last one.
    pub fn row_top(&self, index: usize, m: &ChromeMetrics) -> f32 {
        let captions = self.captions.get(index).copied().unwrap_or_default();
        LIST_PAD_TOP
            + index as f32 * m.palette_row_height
            + captions as f32 * m.palette_group_height
    }

    pub fn list_height(&self, m: &ChromeMetrics) -> f32 {
        self.row_top(self.rows.len(), m) + LIST_PAD_BOTTOM
    }

    /// The part of the list on show.
    pub fn list_window(&self, m: &ChromeMetrics) -> f32 {
        let most = VISIBLE_ROWS * m.palette_row_height + VISIBLE_CAPTIONS * m.palette_group_height;
        self.list_height(m).min(most)
    }

    /// Keep the highlighted row inside the scrolled window, with the caption
    /// over it when it has one.
    pub(crate) fn reveal_highlighted(&mut self, m: &ChromeMetrics) {
        let row = self.row_top(self.highlighted, m);
        let caption = if self.starts_group(self.highlighted) {
            m.palette_group_height
        } else {
            0.0
        };
        let top = row - caption - LIST_PAD_TOP;
        let bottom = row + m.palette_row_height + LIST_PAD_BOTTOM;
        let window = self.list_window(m);
        if top < self.scroll.offset {
            self.scroll.offset = top;
        } else if bottom > self.scroll.offset + window {
            self.scroll.offset = bottom - window;
        }
    }
}

/// Work a widget host hands to the desktop runner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteRunnerRequest {
    Command(PaletteCommand),
    OpenRecent(String),
}

/// What the host does after an activation.
#[derive(Debug, Clone, PartialEq)]
pub enum PaletteOutcome {
    /// Run a command (the palette is closed).
    Command(PaletteCommand),
    /// Open this recent file (desktop runner).
    OpenRecent(String),
    /// The selection changed (maybe on another page): frame these nodes.
    Frame(Vec<NodeId>),
    /// Another page is now active: fit its content.
    FitPage,
    /// Show the Variables panel.
    OpenVariables,
    /// Put this request in the agent's composer.
    AskAgent(String),
    /// Text was replaced in this many layers; the palette stays open.
    Replaced(usize),
    /// Nothing for the host to do beyond a repaint.
    Nothing,
}

impl EditorState {
    /// Whether the palette is open.
    pub fn command_palette_open(&self) -> bool {
        self.editor_ui.command_palette.is_some()
    }

    /// Open the palette in `mode`. The same chord again closes it; the
    /// other mode's chord switches over with an empty query.
    pub fn toggle_command_palette(&mut self, mode: PaletteMode, now_ms: u64) {
        match self.editor_ui.command_palette.as_mut() {
            Some(palette) if palette.mode == mode => {
                self.close_command_palette();
                return;
            }
            Some(palette) => {
                *palette = CommandPaletteState::new(mode);
                palette.input.touch(now_ms);
            }
            None => {
                // End an inline canvas text edit first: the palette takes the
                // keyboard, and a replace must not be overwritten by the
                // edit's stale draft on the next key.
                self.text_edit_commit();
                self.editor_ui.layer_context_menu = None;
                let mut palette = CommandPaletteState::new(mode);
                palette.input.touch(now_ms);
                self.editor_ui.command_palette = Some(palette);
            }
        }
        self.refresh_command_palette();
    }

    pub fn close_command_palette(&mut self) {
        self.editor_ui.command_palette = None;
    }

    /// Rebuild the rows from the query (after every query edit).
    pub fn refresh_command_palette(&mut self) {
        let Some(mut palette) = self.editor_ui.command_palette.take() else {
            return;
        };
        match palette.mode {
            PaletteMode::Commands => {
                let mut rows = rows::command_rows(self, palette.input.text());
                if let Some(ask) = rows::ask_agent_row(self, palette.input.text()) {
                    // Last, but never apart from its own group.
                    let agent = |row: &PaletteRow| row.group == ask.group;
                    let at = rows.iter().rposition(agent).map_or(rows.len(), |i| i + 1);
                    rows.insert(at, ask);
                }
                palette.rows = rows;
                palette.summary.clear();
            }
            PaletteMode::FindLayers => {
                palette.query = FindQuery::parse(palette.input.text());
                let (rows, summary) = rows::find_rows(self, &palette.query);
                palette.rows = rows;
                palette.summary = summary;
            }
        }
        palette.count_captions();
        palette.highlighted = 0;
        palette.scroll.offset = 0.0;
        palette.hover = None;
        self.editor_ui.command_palette = Some(palette);
    }
}

#[cfg(test)]
#[path = "command_palette_tests.rs"]
mod tests;
