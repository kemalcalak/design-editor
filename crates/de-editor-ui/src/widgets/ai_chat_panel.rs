use crate::theme::Theme;
use crate::widgets::ai_chat_chip_row::ChipRowLayout;
pub(crate) use crate::widgets::ai_chat_panel_controls::chat_neutral_feedback_color;
// Re-exported for paint tests that verify hover tint colours.
#[cfg(test)]
pub(crate) use crate::widgets::ai_chat_panel_controls::chat_neutral_hover_color;
use crate::widgets::ai_chat_panel_controls::{paint_attachment_row, ATTACHMENT_ROW_HEIGHT};
use crate::widgets::ai_chat_panel_footer::paint_bottom_toolbar;
use crate::widgets::ai_chat_panel_paint::paint_panel_surface;
use crate::widgets::editor_state_ext::translate;
use crate::widgets::home_surface::{chrome_theme, HomePalette};
use crate::widgets::icons::Icon;
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::{LayoutBox, LayoutCx, PaintCx, Widget, WidgetId};
use crate::{Point2D, Rect};
use de_editor_core::chat::ChatState;
#[cfg(test)]
use de_editor_core::chrome_metrics::ChromeMetrics;
use de_editor_core::{EditorState, PenNodeExt};
use jian_core::text_input::TextInputState;
use jian_widgets::components::select::SelectState;

pub const AI_CHAT_WIDTH: f32 = de_editor_core::chat::DEFAULT_CHAT_PANEL_WIDTH;
pub const AI_CHAT_HEIGHT: f32 = de_editor_core::chat::DEFAULT_CHAT_PANEL_HEIGHT;
pub const AI_CHAT_MIN_WIDTH: f32 = 280.0;
pub const AI_CHAT_MIN_HEIGHT: f32 = 250.0;
pub const AI_CHAT_MAX_RATIO: f32 = 0.8;
pub(crate) const PAD: f32 = 16.0;
/// The default density's sizes, for the tests that press fixed points.
#[cfg(test)]
pub(crate) const HEADER_HEIGHT: f32 = ChromeMetrics::COMPACT.chat_header_height;
pub(crate) const RESIZE_GUTTER: f32 = 4.0;
pub(crate) const RESIZE_CORNER: f32 = 12.0;
#[cfg(test)]
pub(crate) const INPUT_AREA_HEIGHT: f32 = ChromeMetrics::COMPACT.chat_input_height;
#[cfg(test)]
const INPUT_BASE_HEIGHT: f32 = {
    let m = ChromeMetrics::COMPACT;
    m.chat_dock_pad_top + m.chat_input_height + m.chat_control_row + m.chat_dock_margin
};

#[derive(Debug, Clone)]
#[allow(dead_code)] // subtitle/emoji retained for parity with card schema; not painted yet
pub(crate) struct ExampleCard {
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) prompt: String,
    pub(crate) emoji: &'static str,
}

pub(crate) fn example_cards(locale: de_editor_core::Locale) -> [ExampleCard; 4] {
    // A prompt row shows the prompt itself; clicking it fills the input
    // with the same words (#26).
    [
        "chat.prompt.pricing",
        "chat.prompt.onboarding",
        "chat.prompt.dashboard",
        "chat.prompt.deck",
    ]
    .map(|key| {
        let prompt = de_i18n::translate(locale, key).to_string();
        ExampleCard {
            title: prompt.clone(),
            subtitle: String::new(),
            prompt,
            emoji: "",
        }
    })
}

pub struct AIChatPlaceholder<'a> {
    pub id: WidgetId,
    /// Home's tokens mapped onto the editor theme slots (#26), so the
    /// transcript and controls the redesign has not reached yet share
    /// the new surfaces.
    pub theme: Theme,
    /// Home v2 tokens the redesigned chrome paints with directly.
    pub(crate) palette: HomePalette,
    pub state: &'a ChatState,
    pub now_ms: u64,
    pub label_start_with_ai: String,
    pub label_input_placeholder: String,
    pub label_tip_select_elements: String,
    pub label_no_models: String,
    /// The MCP endpoint agents connect to, for the empty state's tip.
    pub(crate) mcp_endpoint: String,
    /// Whether any agent or provider can answer a turn; without one the
    /// model chip becomes Home's "Add a model provider" link.
    pub(crate) usable_agent: bool,
    /// "model · provider" for the selected model, its button's tooltip.
    pub(crate) model_chip_label: String,
    /// The selected model alone, as the model button reads.
    pub(crate) model_name: String,
    /// What every method taking a rect lays out for.
    pub(crate) density: de_editor_core::chrome_metrics::ChromeDensity,
    pub(crate) text_size: de_editor_core::editor_prefs::ChatTextSize,
    /// The step a streaming turn is on, for the composer's bar.
    pub(crate) run_status: Option<crate::widgets::ai_chat_composer_run::RunStatus<'a>>,
    /// How the last unseen turn ended, for the same bar.
    pub(crate) reply_notice: Option<crate::widgets::ai_chat_composer_run::ReplyLine>,
    /// The pointer has rested on a composer button long enough to name it.
    pub(crate) button_tooltip_due: bool,
    /// Installed agent CLIs not connected yet: the model picker offers
    /// them with Connect (#26).
    pub(crate) offline_agents: Vec<de_editor_core::chat::AgentProvider>,
    /// Whether the session select's list is open.
    pub(crate) session_menu_open: bool,
    /// Whether the composer's "+" menu is open, and its hovered row.
    pub(crate) plus_menu_open: bool,
    pub(crate) plus_menu_hover: Option<u8>,
    /// The context panel's rows (#398), resolved only while it is open.
    pub(crate) context_rows: Option<Vec<de_editor_core::chat_context::ChatContextRow>>,
    /// Staged mentions + attachments: "+" shows a dot when
    /// this is non-zero.
    pub(crate) staged_context: usize,
    /// Number of currently selected canvas nodes.
    /// Kept for future affordances; paint tests verify it is seeded correctly.
    #[allow(dead_code)]
    pub(crate) selected_count: usize,
    /// Text painted in the selection chip: selected node name for a
    /// single resolved selection, count label for multi-selection.
    pub(crate) selected_label: Option<String>,
    /// Whether the one selected node is a component or an instance.
    pub(crate) selected_component: bool,
    /// Model-picker dropdown interaction state.
    pub model_picker: &'a SelectState,
    /// Text state for the model-picker search query.
    pub model_picker_input: &'a TextInputState,
    pub design_hover: Option<(usize, usize)>,
    /// Empty-state quick action card under the cursor.
    pub example_hover: Option<usize>,
    pub example_pressed: Option<usize>,
    /// Which bare header button the cursor is over (chevron / maximize
    /// / new chat) — drives their `theme.button_hover` wash.
    pub header_hover: Option<de_editor_core::ChatHeaderButton>,
    /// Whether the chat is pinned into a left column (the Agent tab or
    /// the generation workspace's dock) rather than floating. Pinned, it
    /// has no window to drag or maximize, so the header spends that room
    /// on the session selector instead.
    pub column_pinned: bool,
    /// Composer-only mode: the rail is showing another tab, so the chat
    /// shows nothing but its input box docked at the canvas floor. The
    /// conversation has exactly ONE home (the Agent tab); this is the
    /// launcher that takes you there, not a second place to read it.
    pub composer_only: bool,
    /// Which bottom-toolbar chat control the cursor is over.
    pub footer_hover: Option<de_editor_core::ChatFooterButton>,
    pub header_pressed: Option<de_editor_core::ChatHeaderButton>,
    pub footer_pressed: Option<de_editor_core::ChatFooterButton>,
    /// Localised empty-state example cards.
    pub(crate) examples: [ExampleCard; 4],
    /// Active UI locale.
    pub(crate) locale: de_editor_core::Locale,
    /// What the next generation will style itself with, or `None` when there
    /// is nothing true to report. See `ai_chat_style_receipt`.
    pub(crate) style_receipt: Option<crate::widgets::ai_chat_style_receipt::StyleReceipt>,
    /// The receipt's hover card, present only once its dwell has elapsed.
    /// Resolving it is gated on that so an un-hovered panel does no work for
    /// it at all — see `ai_chat_style_card`.
    pub(crate) style_card: Option<crate::widgets::ai_chat_style_card::StyleCard>,
    /// All open chat tabs (from `state.chat.tabs()`). Kept as an owned
    /// snapshot so the tab row can paint all titles in one pass without
    /// holding a borrow on `state.chat` that conflicts with `Deref`.
    ///
    /// `state` already points to the active tab via `Deref`; this vec
    /// holds the full collection for the tab-row renderer.
    pub(crate) tabs_snapshot: Vec<ChatTabInfo>,
    /// Active tab index (from `state.chat.active_index()`).
    pub(crate) active_tab_index: usize,
    /// Which tab (if any) the cursor is over — drives × close glyph
    /// and hover wash on inactive tabs.
    pub(crate) tab_hover: Option<usize>,
    /// Whether the Parallel Agents picker dropdown is open.
    pub(crate) parallel_agents_picker_open: bool,
    /// Which row (1–6) the cursor is over inside the Parallel Agents picker.
    pub(crate) parallel_agents_picker_hover: Option<u32>,
    /// Localised pre-flight notice for the selected agent's missing MCP
    /// integration, or `None` when it can run a canvas turn. See
    /// `ai_chat_mcp_notice`.
    pub(crate) mcp_notice: Option<String>,
    /// A destructive agent call waiting for Allow / Deny (#398); takes the
    /// notice band's place while it shows.
    pub(crate) permission: Option<crate::widgets::ai_chat_permission_prompt::PermissionView<'a>>,
    /// Opaque, stable per-panel-INSTANCE id used to scope the thread-local
    /// transcript cache. A host allocates ONE id (`Self::next_owner`) for its
    /// persistent widget-host state and stamps every constructed panel with it
    /// via [`Self::owned_by`], so the display-frame hint
    /// (`hit_test_current_build`) only ever reads a build THIS panel resolved —
    /// never one left behind by a different panel after a tab/host switch.
    /// Defaults to `UNOWNED` (0) for plain `from_editor*` constructions (unit
    /// tests / paths that never touch the hint).
    pub(crate) owner: u64,
}

/// The localised notice for the selected agent's missing MCP integration, or
/// `None` when nothing is missing. The CLI name is substituted rather than
/// baked into fifteen catalogs, so a second gated agent needs no new key.
fn mcp_notice_label(ui: &de_editor_core::EditorUiState) -> Option<String> {
    ui.chat_agent_mcp_gap()?;
    let agent = de_editor_core::chat::models::AgentProvider::ALL
        .get(ui.chat_selected_agent)
        .copied()?;
    Some(translate(ui, "chat.mcpRequired").replace("{cli}", agent.name()))
}

/// Minimal per-tab snapshot used by the tab-row painter.
///
/// Only the fields the painter actually reads — avoids a full `ChatState`
/// clone (which includes message histories and attachments).
#[derive(Debug, Clone)]
pub(crate) struct ChatTabInfo {
    /// Tab display title (same as `ChatState::title`).
    pub(crate) title: String,
}

impl<'a> AIChatPlaceholder<'a> {
    pub fn from_editor(state: &'a EditorState) -> Self {
        Self::from_editor_at(state, 0)
    }

    pub fn from_editor_at(state: &'a EditorState, now_ms: u64) -> Self {
        let ui = &state.editor_ui;
        // Build a lightweight snapshot of all tabs so the tab-row painter
        // can iterate titles without holding a borrow on the ChatSessions.
        let tabs_snapshot: Vec<ChatTabInfo> = state
            .chat
            .tabs()
            .iter()
            .map(|tab| ChatTabInfo {
                title: tab.title.clone(),
            })
            .collect();
        let active_tab_index = state.chat.active_index();
        let (selected_label, selected_component) = selection_chip_for_state(state);
        Self {
            id: WidgetId::new(7000),
            theme: chrome_theme(ui.effective_theme_mode()),
            palette: HomePalette::for_mode(ui.effective_theme_mode()),
            state: &state.chat,
            now_ms,
            label_start_with_ai: translate(ui, "chat.empty.title").to_string(),
            label_input_placeholder: translate(ui, "chat.placeholder").to_string(),
            mcp_endpoint: ui.agent_settings.mcp_endpoint_url(),
            usable_agent: state.has_usable_chat_agent(),
            model_chip_label: crate::widgets::home_surface::model_chip_label(state),
            model_name: state
                .chat
                .selected_model_entry()
                .map(|entry| entry.display_name.as_str())
                .or_else(|| state.answering_agent_name())
                .unwrap_or_default()
                .to_string(),
            density: ui.chrome_density,
            text_size: ui.prefs.chat_text_size,
            run_status: crate::widgets::ai_chat_composer_run::run_status(&state.chat),
            reply_notice: crate::widgets::ai_chat_composer_run::reply_line(state),
            button_tooltip_due: crate::widgets::ai_chat_composer_hit::tooltip_due(ui, now_ms),
            offline_agents: crate::widgets::ai_chat_model_picker::offline_agents(state),
            session_menu_open: ui.chat_session_menu_open,
            plus_menu_open: ui.chat_plus_menu_open,
            plus_menu_hover: ui.chat_plus_menu_hover,
            context_rows: ui
                .chat_context_panel_open
                .then(|| de_editor_core::chat_context::chat_context_rows(state)),
            staged_context: de_editor_core::chat_context::staged_context_count(state),
            label_tip_select_elements: translate(ui, "ai.tipSelectElements").to_string(),
            label_no_models: translate(ui, "home.model.addProvider").to_string(),
            selected_count: state.selection_count(),
            selected_label,
            selected_component,
            style_receipt: crate::widgets::ai_chat_style_receipt::StyleReceipt::for_state(state),
            style_card: crate::widgets::ai_chat_style_card::StyleCard::for_state(state, now_ms),
            model_picker: &ui.chat_model_picker,
            model_picker_input: &ui.chat_model_picker_input,
            design_hover: ui.chat_design_block_hover,
            example_hover: ui.chat_example_hover,
            example_pressed: match ui.pressed_button {
                Some(de_editor_core::ButtonPressTarget::ChatExample(index)) => Some(index),
                _ => None,
            },
            column_pinned: ui.chat_pinned(),
            composer_only: ui.chat_composer_only(),
            header_hover: ui.chat_header_hover,
            footer_hover: ui.chat_footer_hover,
            header_pressed: match ui.pressed_button {
                Some(de_editor_core::ButtonPressTarget::ChatHeader(button)) => Some(button),
                _ => None,
            },
            footer_pressed: match ui.pressed_button {
                Some(de_editor_core::ButtonPressTarget::ChatFooter(button)) => Some(button),
                _ => None,
            },
            examples: example_cards(ui.effective_locale()),
            mcp_notice: mcp_notice_label(ui),
            permission: crate::widgets::ai_chat_permission_prompt::permission_view(state),
            locale: ui.effective_locale(),
            tabs_snapshot,
            active_tab_index,
            tab_hover: ui.chat_tab_hover,
            parallel_agents_picker_open: ui.parallel_agents_picker_open,
            parallel_agents_picker_hover: ui.parallel_agents_picker_hover,
            owner: crate::widgets::ai_chat_transcript_cache::UNOWNED,
        }
    }

    /// Allocate a fresh, process-unique panel-owner id. A host calls this ONCE
    /// for its persistent widget-host state; the id is then handed to every
    /// panel it builds via [`Self::owned_by`].
    pub fn next_owner() -> u64 {
        crate::widgets::ai_chat_transcript_cache::next_panel_owner()
    }

    /// Stamp this panel with its host's stable owner id so its transcript-cache
    /// resolves and display-frame hint reads are scoped to this panel instance.
    /// A no-op-shaped builder: hosts append `.owned_by(self.chat_panel_owner)`
    /// at the paint / cursor-probe / cursor-hint construction sites.
    pub fn owned_by(mut self, owner: u64) -> Self {
        self.owner = owner;
        self
    }

    /// Height of the staged-attachment row — `0` when none is staged.
    pub(crate) fn attachment_row_h(&self) -> f32 {
        if self.state.pending_attachments.is_empty() {
            0.0
        } else {
            ATTACHMENT_ROW_HEIGHT
        }
    }

    /// What the chips add to the dock above the text — `0` when neither is
    /// live, so a user with nothing pinned and nothing selected gets no
    /// empty band there.
    pub(crate) fn chip_row_h(&self) -> f32 {
        if self.style_receipt.is_some() || self.selected_count > 0 {
            let m = self.density.metrics();
            m.chat_chip_inset + m.composer_chip_height - m.chat_dock_pad_top
        } else {
            0.0
        }
    }

    /// Height of the pre-flight MCP notice — `0` when the selected agent can
    /// run a canvas turn, so a correctly configured panel never pays a row
    /// for it (same rule as the attachment and chip rows above).
    pub(crate) fn mcp_notice_row_h(&self) -> f32 {
        use crate::widgets::ai_chat_mcp_notice::MCP_NOTICE_ROW_HEIGHT;
        match &self.permission {
            Some(view) => view.height(),
            None if self.mcp_notice.is_some() => MCP_NOTICE_ROW_HEIGHT,
            None => 0.0,
        }
    }

    /// The MCP notice's row, at the top of the input block. `None` when there
    /// is nothing to say — the single rect source paint and hit-test read.
    pub(crate) fn mcp_notice_row(&self, rect: Rect) -> Option<Rect> {
        let h = self.mcp_notice_row_h();
        if h <= 0.0 {
            return None;
        }
        let input = self.input_rect(rect);
        Some(Rect {
            origin: input.origin,
            size: Point2D::new(input.size.x, h),
        })
    }

    /// The input block with the notice row (if any) already taken off the top,
    /// so every row below it lands in the same place whether or not the notice
    /// is showing.
    pub(crate) fn input_rows_rect(&self, rect: Rect) -> Rect {
        let input = self.input_rect(rect);
        let offset = self.mcp_notice_row_h();
        Rect {
            origin: Point2D::new(input.origin.x, input.origin.y + offset),
            size: Point2D::new(input.size.x, (input.size.y - offset).max(0.0)),
        }
    }

    /// Where the live chips sit. The single rect source paint and hit-test
    /// both read — see `ai_chat_chip_row`. The chips are sized from their
    /// labels as paint measured them (#451).
    pub(crate) fn chip_row(&self, input_rect: Rect) -> ChipRowLayout {
        self.chip_row_with(input_rect, &mut LabelWidths::cached())
    }

    /// [`chip_row`](Self::chip_row) through `widths`: paint passes a
    /// measuring pass, every hit-test the cached one.
    pub(crate) fn chip_row_with(
        &self,
        input_rect: Rect,
        widths: &mut LabelWidths<'_>,
    ) -> ChipRowLayout {
        let _density = self.density_scope();
        let style_w = self
            .style_receipt
            .as_ref()
            .zip(self.style_receipt_label())
            .map(|(receipt, label)| {
                crate::widgets::ai_chat_style_receipt::chip_width(
                    widths,
                    &label,
                    receipt.swatches.len(),
                    receipt.clearable,
                )
            });
        let selection_w = (self.selected_count > 0).then(|| {
            crate::widgets::ai_chat_chip_row::selection_chip_width(
                widths,
                &self.selection_chip_label(),
            )
        });
        crate::widgets::ai_chat_chip_row::chip_row_layout(style_w, selection_w, input_rect)
    }

    /// The receipt's label, already formatted for the active locale.
    pub(crate) fn style_receipt_label(&self) -> Option<String> {
        let receipt = self.style_receipt.as_ref()?;
        Some(de_i18n::translate(self.locale, "ai.pinnedStyle").replace("{{name}}", &receipt.name))
    }

    /// Where the pinned-style chip sits, or `None` when no style is in force.
    /// The same rect paint and hit-test read — see `ai_chat_chip_row`.
    pub fn style_chip_rect(&self, rect: Rect) -> Option<Rect> {
        if self.composer_only {
            return self.composer_layout(rect).style;
        }
        self.chip_row(self.input_rows_rect(rect)).style
    }

    /// Whether the chip's detail card is on screen at this panel's `now_ms`.
    /// Hosts read this to keep a dwell wake alive past the instant it retires.
    pub fn style_card_showing(&self) -> bool {
        self.style_card.is_some()
    }

    /// Whether the cursor rests on the pinned-style chip — the hover the
    /// detail card's dwell clock is started and stopped by.
    ///
    /// The whole chip counts, ✕ included: the card hangs above the row, so it
    /// never covers the clear button it would be competing with, and a card
    /// that blinked out as the cursor crossed onto the ✕ would read as a bug.
    /// An open model picker suppresses it for the same reason the footer's
    /// hover does — that dropdown is painted over this row.
    pub fn style_chip_hover_at(&self, rect: Rect, point: Point2D) -> bool {
        let minimized = self.state.is_minimized() && !self.composer_only;
        if minimized || self.model_picker.open || self.style_receipt.is_none() {
            return false;
        }
        self.style_chip_rect(rect)
            .is_some_and(|chip| chip.contains(point))
    }

    pub(crate) fn style_receipt_clear_rect(&self, input_rect: Rect) -> Option<Rect> {
        let receipt = self.style_receipt.as_ref()?;
        let chip = self.chip_row(input_rect).style?;
        crate::widgets::ai_chat_style_receipt::clear_rect(receipt, chip)
    }

    pub(crate) fn selection_chip_label(&self) -> String {
        self.selected_label.clone().unwrap_or_else(|| {
            de_i18n::translate(self.locale, "common.selected")
                .replace("{{count}}", &self.selected_count.to_string())
        })
    }

    pub(crate) fn selection_chip_rect(&self, input_rect: Rect) -> Option<Rect> {
        self.chip_row(input_rect).selection
    }

    pub(crate) fn selection_chip_clear_rect(&self, input_rect: Rect) -> Option<Rect> {
        self.selection_chip_rect(input_rect)
            .map(crate::widgets::ai_chat_composer::chip_clear)
    }

    /// Total input-block height, including the attachment row when
    /// attachments are staged.
    #[cfg(test)]
    pub(crate) fn input_height(&self) -> f32 {
        self.input_height_for_width(self.state.panel_width, self.state.panel_height)
    }

    /// Text-area height for an input `input_w` wide inside a panel `panel_h`
    /// tall. The panel height is what caps the growth — see
    /// [`max_input_lines`].
    ///
    /// [`max_input_lines`]: crate::widgets::ai_chat_input_text::max_input_lines
    pub(crate) fn input_area_height_for_input_width(&self, input_w: f32, panel_h: f32) -> f32 {
        let _density = self.density_scope();
        let lines = crate::widgets::ai_chat_input_text::visible_input_line_count(
            self.state.input.text(),
            input_w,
            panel_h,
        );
        crate::widgets::ai_chat_input_text::input_area_height(lines)
    }

    pub(crate) fn input_area_height_for_width(&self, panel_w: f32, panel_h: f32) -> f32 {
        let m = self.density.metrics();
        let input_w = (panel_w - m.chat_dock_margin * 2.0 - m.chat_dock_text_inset * 2.0).max(0.0);
        self.input_area_height_for_input_width(input_w, panel_h)
    }

    pub(crate) fn input_height_for_width(&self, panel_w: f32, panel_h: f32) -> f32 {
        let m = self.density.metrics();
        self.mcp_notice_row_h()
            + self.chip_row_h()
            + m.chat_dock_pad_top
            + self.input_area_height_for_width(panel_w, panel_h)
            + m.chat_control_row
            + self.attachment_row_h()
            + m.chat_dock_margin
    }

    /// The docked composer: the chips, the text, any staged attachments and
    /// the "+ · @ · model · send" row, below the notice row.
    pub(crate) fn composer_card(&self, rect: Rect) -> Rect {
        if self.composer_only {
            return self.composer_layout(rect).card;
        }
        let rows = self.input_rows_rect(rect);
        let height = (rows.size.y - self.density.metrics().chat_dock_margin).max(0.0);
        Rect::xywh(rows.origin.x, rows.origin.y, rows.size.x, height)
    }

    /// Top of the "+ · @ · model · send" row inside the composer card.
    pub(crate) fn toolbar_top(&self, rect: Rect) -> f32 {
        let text = self.input_text_rect(rect);
        text.origin.y + text.size.y + self.attachment_row_h()
    }

    pub(crate) fn input_area_height_for_rect(&self, rect: Rect) -> f32 {
        self.input_area_height_for_width(rect.size.x, rect.size.y)
    }

    pub(crate) fn input_height_for_rect(&self, rect: Rect) -> f32 {
        self.input_height_for_width(rect.size.x, rect.size.y)
    }

    pub(crate) fn maximize_icon(&self) -> Icon {
        [Icon::Maximize, Icon::Minimize][self.state.maximized as usize]
    }

    pub(crate) fn is_streaming(&self) -> bool {
        self.state.messages.iter().any(|message| message.streaming)
    }

    /// Region available to the empty-state suggestion stack: everything
    /// between the header divider and the bottom-anchored composer block.
    /// A short panel rect is what keeps the hint / example pills / tip lines from running into
    /// the composer — paint clips to it and pills that do not fully fit
    /// are dropped (see `paint_examples`).
    pub fn empty_state_region(&self, rect: Rect) -> Rect {
        let top = rect.origin.y + self.density.metrics().chat_header_height + 1.0;
        let bottom = rect.origin.y + rect.size.y - self.input_height_for_rect(rect);
        Rect {
            origin: Point2D::new(rect.origin.x, top),
            size: Point2D::new(rect.size.x, (bottom - top).max(0.0)),
        }
    }

    pub fn body_rect(&self, rect: Rect) -> Rect {
        // The composer shows no transcript, so nothing of it is under a
        // wheel or a pointer.
        if self.composer_only {
            return Rect::ZERO;
        }
        let m = self.density.metrics();
        let body_top = rect.origin.y + m.chat_header_height + m.chat_body_gap;
        let body_bottom =
            rect.origin.y + rect.size.y - self.input_height_for_rect(rect) - PAD - 8.0;
        Rect {
            origin: Point2D::new(rect.origin.x + PAD, body_top),
            size: Point2D::new(rect.size.x - PAD * 2.0, (body_bottom - body_top).max(0.0)),
        }
    }

    /// Maximum transcript scroll offset (px) for the panel laid out at
    /// `rect`: `content_height - body_height`, clamped at 0. The host's
    /// wheel handler clamps the stored offset to this and re-pins to the
    /// bottom once it is reached.
    pub fn transcript_scroll_max(&self, rect: Rect) -> f32 {
        let _density = self.density_scope();
        let body = self.body_rect(rect);
        // Resolve owner-scoped so a rebuild here tags the slot with this panel's
        // owner (rather than clobbering it to UNOWNED), keeping the native
        // cursor-shape hint matching between wheel events and paints.
        (crate::widgets::ai_chat_transcript_cache::cached_canonical_transcript_owned(
            self.owner,
            &self.state.messages,
            body,
            self.locale,
        )
        .total_height
            - body.size.y)
            .max(0.0)
    }

    /// The model picker, opening upward from the composer and right-aligned
    /// with it, at Home's picker width when the panel has room.
    pub(crate) fn model_picker_rect(&self, rect: Rect, _input_rect: Rect) -> Rect {
        let height = crate::widgets::ai_chat_model_picker::picker_view_height(
            &self.state.available_models,
            &self.offline_agents,
            self.model_picker_input.text(),
        );
        let card = self.composer_card(rect);
        let width = card
            .size
            .x
            .min(crate::widgets::home_surface::HOME_MODEL_PICKER_W);
        // Above the composer. In a short window it slides down rather than
        // leave the screen: pinned into the rail it stops at the rail's top
        // (just under the window strip); the floating panel and the composer-only
        // card are overlays, so their picker may leave them but stops at the
        // window's top.
        let above = card.origin.y - 6.0 - height;
        let top = if self.column_pinned {
            above.max(rect.origin.y)
        } else {
            above.max(0.0)
        };
        Rect::xywh(card.origin.x + card.size.x - width, top, width, height)
    }

    pub fn model_picker_bounds(&self, rect: Rect) -> Option<Rect> {
        if (self.state.is_minimized() && !self.composer_only) || !self.model_picker.open {
            return None;
        }
        let input_rect = self.input_rect(rect);
        Some(self.model_picker_rect(rect, input_rect))
    }

    pub fn input_rect(&self, rect: Rect) -> Rect {
        let input_h = self.input_height_for_rect(rect);
        let margin = self.density.metrics().chat_dock_margin;
        Rect {
            origin: Point2D::new(
                rect.origin.x + margin,
                rect.origin.y + rect.size.y - input_h,
            ),
            size: Point2D::new(rect.size.x - margin * 2.0, input_h),
        }
    }

    pub fn input_text_rect(&self, rect: Rect) -> Rect {
        if self.composer_only {
            return self.composer_layout(rect).field;
        }
        let card = self.composer_card(rect);
        let m = self.density.metrics();
        Rect {
            origin: Point2D::new(
                card.origin.x + m.chat_dock_text_inset,
                card.origin.y + self.chip_row_h() + m.chat_dock_pad_top,
            ),
            size: Point2D::new(
                (card.size.x - m.chat_dock_text_inset * 2.0).max(0.0),
                self.input_area_height_for_rect(rect),
            ),
        }
    }

    pub fn input_caret_rect(&self, rect: Rect) -> Rect {
        if self.composer_only {
            let mut widths = LabelWidths::cached();
            return self
                .composer_text(&self.composer_layout(rect), &mut widths)
                .caret_rect(self.state, &mut widths);
        }
        let _density = self.density_scope();
        let input_text = self.input_text_rect(rect);
        crate::widgets::ai_chat_input_text::input_caret_rect(
            self.state,
            input_text,
            input_text.size.y,
        )
    }

    /// Resolved `(current, max)` scroll offset of the draft input for the
    /// panel laid out at `rect`. `max == 0.0` while the text still fits.
    ///
    /// `current` is what is on screen right now, which is not always the
    /// stored offset — the caret overrides it after any caret motion — so a
    /// wheel must apply its delta to this, not to `chat.input_scroll`.
    pub fn input_scroll_state(&self, rect: Rect) -> (f32, f32) {
        if self.composer_only {
            let text = self.composer_text(&self.composer_layout(rect), &mut LabelWidths::cached());
            return (text.scroll, text.max_scroll);
        }
        let _density = self.density_scope();
        let input_text = self.input_text_rect(rect);
        let view = crate::widgets::ai_chat_input_text::measured_input_text_view(
            self.state,
            input_text,
            input_text.size.y,
        );
        (view.scroll, view.max_scroll)
    }

    /// Byte offset the caret moves to when it steps one visual line
    /// up / down inside the draft input.
    pub fn input_vertical_caret_offset(&self, rect: Rect, down: bool) -> Option<usize> {
        if self.composer_only {
            let mut widths = LabelWidths::cached();
            let text = self.composer_text(&self.composer_layout(rect), &mut widths);
            return Some(text.offset_vertical(self.state, down, &mut widths));
        }
        let _density = self.density_scope();
        let input_text = self.input_text_rect(rect);
        crate::widgets::ai_chat_input_text::vertical_caret_offset(
            self.state,
            input_text,
            input_text.size.y,
            down,
        )
    }
}

/// The selection chip's label, and whether the one selected node is a
/// component or an instance of one. Both come from one walk to the node.
fn selection_chip_for_state(state: &EditorState) -> (Option<String>, bool) {
    use jian_ops_schema::node::PenNode;
    match state.selection_count() {
        0 => (None, false),
        1 => {
            let Some(id) = state.selection.set.first().filter(|id| id.is_real()) else {
                return (None, false);
            };
            let node = de_editor_core::walkers::find_node(state.active_children(), id);
            let component = match node {
                Some(PenNode::Ref(_)) => true,
                Some(PenNode::Frame(frame)) => frame.reusable == Some(true),
                _ => false,
            };
            let name = node
                .and_then(|node| node.base().name.as_deref())
                .map(str::trim)
                .filter(|name| !name.is_empty());
            (Some(name.unwrap_or(id.as_str()).to_string()), component)
        }
        count => {
            let label = de_i18n::translate(state.editor_ui.effective_locale(), "common.selected")
                .replace("{{count}}", &count.to_string());
            (Some(label), false)
        }
    }
}

/// The composer card's bottom row (#26): "+" and "@" on the left, then the
/// model and the round send / stop button on the right.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FooterLayout {
    /// "+" — opens the menu with attach, library, thinking, agents and the
    /// context panel.
    pub(crate) plus: Rect,
    /// "@" — starts a mention in the draft. The pill over the canvas has
    /// none.
    pub(crate) mention: Option<Rect>,
    /// The model's name, or the "Add a model provider" link.
    pub(crate) model: Rect,
    /// Stop — shares the send slot while a turn streams.
    pub(crate) stop: Rect,
    /// Round send button.
    pub(crate) send: Rect,
}

#[path = "ai_chat_panel/widget_paint.rs"]
mod widget_paint;

#[cfg(test)]
#[path = "ai_chat_panel/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "ai_chat_panel/tests_paint.rs"]
mod tests_paint;

#[cfg(test)]
#[path = "ai_chat_panel/tests_minimized_paint.rs"]
mod tests_minimized_paint;

#[cfg(test)]
#[path = "ai_chat_panel/tests_transcript.rs"]
mod tests_transcript;

#[cfg(test)]
#[path = "ai_chat_panel/tests_selected_chip.rs"]
mod tests_selected_chip;

#[cfg(test)]
#[path = "ai_chat_panel/tests_context.rs"]
mod tests_context;
