//! The chat's permission prompt (#398): when "Ask before destructive agent
//! actions" is on and the agent calls a tool that deletes or overwrites
//! something, its call waits here — a sentence naming what it would do and
//! Allow / Deny buttons — in the band above the input that the MCP notice
//! uses (the prompt wins when both apply: the turn is blocked on it).
//!
//! The buttons are sized from their labels, so the layout is written once
//! against `LabelWidths`: paint measures, the backend-less hit-test reads
//! the kept widths.

use crate::widgets::label_widths::LabelWidths;
use crate::widgets::{text_metrics, PaintCx};
use crate::{Point2D, Rect, TextLayout, Theme};

const PAD_X: f32 = 8.0;
const GAP: f32 = 6.0;
const BUTTON_H: f32 = 22.0;
const BUTTON_PAD_X: f32 = 10.0;
const FONT_SIZE: f32 = 11.0;
const BUTTON_FONT: f32 = 11.5;
const RADIUS: f32 = 6.0;
const DETAIL_ROW_H: f32 = 16.0;
/// Lines the arguments may take in the docked chat and over the canvas: a
/// value kept short by the core fits them, its end included.
const DOCKED_DETAIL_ROWS: usize = 3;
const COMPOSER_DETAIL_ROWS: usize = 2;
/// Space over the text and under the buttons of a stacked prompt.
const STACK_PAD_Y: f32 = 7.0;

/// What the prompt shows for one frame. Borrowed: the sentence is made once
/// with the prompt (`PermissionPrompt::sentence_in`) and the button labels
/// are the catalog's own strings, so building it per frame allocates nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PermissionView<'a> {
    pub(crate) sentence: std::borrow::Cow<'a, str>,
    /// What an outside tool is called with; empty for one line only.
    pub(crate) details: &'a str,
    /// The whole call, for the card a resting pointer earns.
    pub(crate) full: &'a str,
    pub(crate) detail_rows: usize,
    pub(crate) allow: &'static str,
    pub(crate) deny: &'static str,
}

impl PermissionView<'_> {
    /// With details the buttons sit under the text: beside them the name of
    /// an outside tool, or how a path ends, would be cut off.
    fn stacked(&self) -> bool {
        !self.details.is_empty()
    }

    /// Height of the band: one row, or two lines of sentence, the details
    /// and the buttons.
    pub(crate) fn height(&self) -> f32 {
        if self.stacked() {
            let lines = (2 + self.detail_rows) as f32 * DETAIL_ROW_H;
            STACK_PAD_Y * 2.0 + lines + GAP + BUTTON_H
        } else {
            super::ai_chat_mcp_notice::MCP_NOTICE_ROW_HEIGHT
        }
    }
}

/// The prompt for the active chat tab, or `None` when no call is waiting
/// (an answered prompt is gone from view until the host consumes it).
pub(crate) fn permission_view(state: &de_editor_core::EditorState) -> Option<PermissionView<'_>> {
    let prompt = state
        .chat
        .permission_prompt
        .as_ref()
        .filter(|prompt| prompt.decision.is_none())?;
    let locale = state.editor_ui.effective_locale();
    Some(PermissionView {
        sentence: prompt.sentence_in(locale),
        details: &prompt.details,
        full: &prompt.full_details,
        detail_rows: if state.editor_ui.chat_composer_only() {
            COMPOSER_DETAIL_ROWS
        } else {
            DOCKED_DETAIL_ROWS
        },
        allow: de_i18n::translate(locale, "chat.permission.allow"),
        deny: de_i18n::translate(locale, "chat.permission.deny"),
    })
}

/// Where the two buttons sit inside the band `row`, right-aligned: Deny,
/// then Allow at the far right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PermissionLayout {
    pub(crate) allow: Rect,
    pub(crate) deny: Rect,
    /// Room left for the sentence, from the row's left padding.
    pub(crate) text_right: f32,
}

pub(crate) fn permission_layout_with(
    row: Rect,
    view: &PermissionView<'_>,
    widths: &mut LabelWidths<'_>,
) -> PermissionLayout {
    let button = |label: &str, widths: &mut LabelWidths<'_>| {
        widths.chrome(label, BUTTON_FONT) + BUTTON_PAD_X * 2.0
    };
    let allow_w = button(view.allow, widths);
    let deny_w = button(view.deny, widths);
    let y = if view.stacked() {
        row.origin.y + row.size.y - STACK_PAD_Y - BUTTON_H
    } else {
        row.origin.y + (row.size.y - BUTTON_H) / 2.0
    };
    let right = row.origin.x + row.size.x - PAD_X;
    let allow = Rect::xywh(right - allow_w, y, allow_w, BUTTON_H);
    let deny = Rect::xywh(allow.origin.x - GAP - deny_w, y, deny_w, BUTTON_H);
    PermissionLayout {
        allow,
        deny,
        text_right: if view.stacked() {
            right
        } else {
            deny.origin.x - GAP
        },
    }
}

/// `Some(true)` on Allow, `Some(false)` on Deny, `None` elsewhere.
pub(crate) fn permission_hit(row: Rect, view: &PermissionView<'_>, point: Point2D) -> Option<bool> {
    let layout = permission_layout_with(row, view, &mut LabelWidths::cached());
    if layout.allow.contains(point) {
        Some(true)
    } else if layout.deny.contains(point) {
        Some(false)
    } else {
        None
    }
}

fn label(cx: &mut PaintCx<'_>, text: &str, size: f32, color: crate::Color, x: f32, rect: Rect) {
    let layout = TextLayout::single_run(
        text,
        text_metrics::CHROME_FONT_FAMILY,
        size,
        color.to_jian(),
        Point2D::new(0.0, 0.0),
    );
    cx.backend.draw_text(
        &layout,
        Point2D::new(x, jian_widgets::centered_text_baseline_y(rect, size)),
    );
}

/// `text` in at most `rows` lines of `room`, the last one cut when there is
/// more.
fn wrapped(cx: &mut PaintCx<'_>, text: &str, room: f32, rows: usize) -> Vec<String> {
    let family = text_metrics::CHROME_FONT_FAMILY;
    let mut widths = LabelWidths::measuring(&mut *cx.backend);
    let lines = widths.wrap(text, room, FONT_SIZE, family, 400);
    let mut shown: Vec<String> = lines.iter().take(rows).cloned().collect();
    if lines.len() > rows {
        let rest = lines[rows - 1..].join(" ");
        let cut = widths.fit(&rest, room, FONT_SIZE, family, 400).to_string();
        shown[rows - 1] = cut;
    }
    shown
}

/// Paint the band: the sentence on an accent-tinted surface, Deny as an
/// outlined button and Allow as the filled one.
pub(crate) fn paint_permission_prompt(
    cx: &mut PaintCx<'_>,
    row: Rect,
    theme: Theme,
    view: &PermissionView<'_>,
) {
    if row.size.x <= 0.0 || row.size.y <= 0.0 {
        return;
    }
    let layout = permission_layout_with(row, view, &mut LabelWidths::measuring(&mut *cx.backend));
    cx.backend
        .fill_round_rect(row, RADIUS, theme.accent.with_alpha(0.10));
    cx.backend
        .stroke_round_rect(row, RADIUS, theme.accent.with_alpha(0.45), 1.0);
    let text_x = row.origin.x + PAD_X;
    let room = (layout.text_right - text_x).max(0.0);
    let sentence_rows = if view.stacked() { 2 } else { 1 };
    let mut lines: Vec<_> = wrapped(cx, &view.sentence, room, sentence_rows)
        .into_iter()
        .map(|line| (line, theme.foreground))
        .collect();
    if !view.details.is_empty() {
        let details = wrapped(cx, view.details, room, view.detail_rows);
        lines.extend(
            details
                .into_iter()
                .map(|line| (line, theme.muted_foreground)),
        );
    }
    // Centred over the buttons, or beside them when there is only a line.
    let bottom = if view.stacked() {
        layout.allow.origin.y - GAP + STACK_PAD_Y
    } else {
        row.origin.y + row.size.y
    };
    let top = (row.origin.y + bottom - lines.len() as f32 * DETAIL_ROW_H) / 2.0;
    for (n, (text, color)) in lines.iter().enumerate() {
        let y = top + n as f32 * DETAIL_ROW_H;
        let line = Rect::xywh(row.origin.x, y, row.size.x, DETAIL_ROW_H);
        label(cx, text, FONT_SIZE, *color, text_x, line);
    }

    cx.backend
        .stroke_round_rect(layout.deny, RADIUS, theme.border, 1.0);
    let deny_x = text_metrics::centered_text_x(cx.backend, view.deny, BUTTON_FONT, layout.deny);
    label(
        cx,
        view.deny,
        BUTTON_FONT,
        theme.foreground,
        deny_x,
        layout.deny,
    );

    cx.backend
        .fill_round_rect(layout.allow, RADIUS, theme.accent);
    let allow_x = text_metrics::centered_text_x(cx.backend, view.allow, BUTTON_FONT, layout.allow);
    label(
        cx,
        view.allow,
        BUTTON_FONT,
        theme.accent_foreground,
        allow_x,
        layout.allow,
    );
}

/// The whole call on a card above the band, as wide as it, for a pointer
/// resting there. It grows up to `ceiling`; what does not fit ends in "…".
pub(crate) fn paint_permission_details(
    cx: &mut PaintCx<'_>,
    band: Rect,
    ceiling: f32,
    theme: Theme,
    full: &str,
) {
    let room = band.size.x - PAD_X * 2.0;
    let bottom = band.origin.y - GAP;
    let rows = ((bottom - ceiling - PAD_X * 2.0) / DETAIL_ROW_H).floor();
    if full.is_empty() || rows < 1.0 || room <= 0.0 {
        return;
    }
    let mut lines = Vec::new();
    for line in full.lines() {
        let left = (rows as usize).saturating_sub(lines.len());
        if left == 0 {
            if let Some(last) = lines.last_mut() {
                *last = "…".to_string();
            }
            break;
        }
        lines.extend(wrapped(cx, line, room, left));
    }
    let height = lines.len() as f32 * DETAIL_ROW_H + PAD_X * 2.0;
    let card = Rect::xywh(band.origin.x, bottom - height, band.size.x, height);
    cx.backend.fill_round_rect(card, RADIUS, theme.popover);
    cx.backend
        .stroke_round_rect(card, RADIUS, theme.border, 1.0);
    for (n, line) in lines.iter().enumerate() {
        let y = card.origin.y + PAD_X + n as f32 * DETAIL_ROW_H;
        let row = Rect::xywh(card.origin.x, y, card.size.x, DETAIL_ROW_H);
        let color = theme.popover_foreground;
        label(cx, line, FONT_SIZE, color, card.origin.x + PAD_X, row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::test_family_gap_backend::FamilyGapBackend;

    fn view() -> PermissionView<'static> {
        PermissionView {
            sentence: "Let the agent delete layer “Hero”?".into(),
            details: "",
            full: "",
            detail_rows: DOCKED_DETAIL_ROWS,
            allow: "Allow",
            deny: "Deny",
        }
    }

    #[test]
    fn painted_buttons_are_the_ones_hit_tested() {
        crate::widgets::label_widths::reset();
        let row = Rect::xywh(10.0, 100.0, 340.0, 30.0);
        let mut backend = FamilyGapBackend::default();
        let painted =
            permission_layout_with(row, &view(), &mut LabelWidths::measuring(&mut backend));
        let cached = permission_layout_with(row, &view(), &mut LabelWidths::cached());
        assert_eq!(painted, cached);
        let centre = |r: Rect| Point2D::new(r.origin.x + r.size.x / 2.0, r.origin.y + 10.0);
        assert_eq!(
            permission_hit(row, &view(), centre(painted.allow)),
            Some(true)
        );
        assert_eq!(
            permission_hit(row, &view(), centre(painted.deny)),
            Some(false)
        );
        assert_eq!(
            permission_hit(row, &view(), Point2D::new(row.origin.x + 20.0, 110.0)),
            None
        );
        assert!(painted.allow.origin.x + painted.allow.size.x <= row.origin.x + row.size.x);
        assert!(painted.deny.origin.x + painted.deny.size.x < painted.allow.origin.x);
    }

    /// The arguments get lines of their own, between the sentence and the
    /// buttons.
    #[test]
    fn the_arguments_stand_between_the_sentence_and_the_buttons() {
        crate::widgets::label_widths::reset();
        let args = "body: a long text that has to be cut, repo: me/site, title: Something";
        let view = PermissionView {
            details: args,
            ..view()
        };
        let row = Rect::xywh(10.0, 100.0, 340.0, view.height());
        assert!(row.size.y > super::super::ai_chat_mcp_notice::MCP_NOTICE_ROW_HEIGHT);
        let mut backend = FamilyGapBackend::default();
        let theme = Theme::dark();
        paint_permission_prompt(
            &mut PaintCx {
                backend: &mut backend,
            },
            row,
            theme,
            &view,
        );
        let layout = permission_layout_with(row, &view, &mut LabelWidths::cached());
        let painted = |start: &str| {
            let run = backend.runs.iter().find(|run| run.text.starts_with(start));
            run.unwrap_or_else(|| panic!("{start} is painted"))
        };
        let (sentence, details) = (painted("Let the"), painted("body: a"));
        assert!(details.origin.y > sentence.origin.y + FONT_SIZE);
        assert!(details.origin.y < layout.allow.origin.y);
        for run in [sentence, details] {
            assert!(run.right_edge() <= layout.text_right + 0.5, "{}", run.text);
        }
    }

    /// In the narrow docked chat the buttons go under the text, so the name
    /// of the tool that asks is read whole.
    #[test]
    fn a_docked_question_names_its_tool_in_full() {
        use de_editor_core::agent_permission::{DestructiveAction, PermissionPrompt};
        let mut state = de_editor_core::EditorState::sample();
        state.editor_ui.home.hide();
        state.editor_ui.sidebar_open = true;
        state.editor_ui.slides_panel.tab = de_editor_core::LeftPanelTab::Chat;
        let prompt = PermissionPrompt::new(
            &state,
            1,
            "mcp__github__create_issue",
            DestructiveAction::ExternalTool,
            r#"{"repo":"me/site"}"#,
        );
        state.chat.permission_prompt = Some(prompt);
        for locale in de_i18n::Locale::ALL {
            state.editor_ui.locale = locale;
            let view = permission_view(&state).expect("a call waits");
            // The test face is far wider than Manrope: 264 px of real text.
            let row = Rect::xywh(0.0, 0.0, 340.0, view.height());
            let mut backend = FamilyGapBackend::default();
            let mut cx = PaintCx {
                backend: &mut backend,
            };
            paint_permission_prompt(&mut cx, row, Theme::dark(), &view);
            let layout = permission_layout_with(row, &view, &mut LabelWidths::cached());
            let text = |run: &&crate::widgets::test_family_gap_backend::PaintedRun| {
                run.origin.y < layout.allow.origin.y
            };
            let runs: Vec<_> = backend.runs.iter().filter(text).collect();
            let shown: String = runs.iter().map(|run| run.text.as_str()).collect();
            assert!(shown.contains("create_issue"), "{locale:?}: {shown}");
            assert!(shown.contains("me/site"), "{locale:?}: {shown}");
            assert!(runs.iter().all(|run| run.right_edge() <= row.size.x));
            assert!(layout.allow.origin.y + BUTTON_H < row.size.y);
        }
    }

    /// The end of a long path is on the prompt, and a resting pointer gets
    /// all of it, docked and over the canvas.
    #[test]
    fn a_long_path_shows_its_end_and_the_rest_on_hover() {
        use crate::widgets::ai_chat_composer_hit::next_deadline_ms;
        use crate::widgets::{AIChatPlaceholder, Widget};
        use de_editor_core::agent_permission::{DestructiveAction, PermissionPrompt};
        let path = format!("/Users/me/{}secrets.env", "projects/".repeat(12));
        for tab in [
            de_editor_core::LeftPanelTab::Chat,
            de_editor_core::LeftPanelTab::Layers,
        ] {
            let mut state = de_editor_core::EditorState::sample();
            state.editor_ui.home.hide();
            state.editor_ui.sidebar_open = true;
            state.editor_ui.slides_panel.tab = tab;
            let tool = "mcp__files__write_file";
            let args = format!(r#"{{"path":"{path}"}}"#);
            let action = DestructiveAction::ExternalTool;
            state.chat.permission_prompt =
                Some(PermissionPrompt::new(&state, 1, tool, action, &args));
            let rect = Rect::xywh(0.0, 0.0, 460.0, 700.0);
            let paint = |state: &de_editor_core::EditorState, now_ms| {
                let mut backend = FamilyGapBackend::default();
                let mut cx = PaintCx {
                    backend: &mut backend,
                };
                AIChatPlaceholder::from_editor_at(state, now_ms).paint(&mut cx, rect);
                let texts = backend.runs.iter().map(|run| run.text.as_str());
                texts.collect::<String>()
            };
            let shown = paint(&state, 0);
            assert!(shown.contains("secrets.env"), "{tab:?}: {shown}");
            assert!(!shown.contains(&path), "{tab:?}");

            // Rest on the band: one wake, then the card.
            let panel = AIChatPlaceholder::from_editor(&state);
            let band = (0..700).map(|y| Point2D::new(230.0, y as f32)).find(|at| {
                panel.footer_hover_at(rect, *at)
                    == Some(de_editor_core::ChatFooterButton::Permission)
            });
            assert!(band.is_some(), "{tab:?}: the band is hovered");
            let hover = Some(de_editor_core::ChatFooterButton::Permission);
            state.editor_ui.set_chat_button_hover(None, hover, 0);
            let due = next_deadline_ms(&state.editor_ui, 0).expect("a wake");
            assert!(!paint(&state, due - 1).contains(&path));
            assert!(paint(&state, due).contains(&path), "{tab:?}: all of it");
        }
    }

    /// A call too long for the room above ends in "…" inside the card.
    #[test]
    fn a_card_without_room_for_the_call_says_that_there_is_more() {
        let full = (0..40)
            .map(|n| format!("arg{n}: {n}\n"))
            .collect::<String>();
        let mut backend = FamilyGapBackend::default();
        let mut cx = PaintCx {
            backend: &mut backend,
        };
        let band = Rect::xywh(0.0, 200.0, 300.0, 60.0);
        paint_permission_details(&mut cx, band, 0.0, Theme::dark(), &full);
        assert_eq!(backend.runs.last().expect("painted").text, "…");
        assert!(backend.runs.iter().all(|run| run.origin.y > 0.0));
        assert!(backend.runs.iter().all(|run| run.origin.y < 200.0));
    }
}
