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
/// One line of text above the buttons' middle, another below it.
const DETAIL_ROW_H: f32 = 16.0;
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
    /// The buttons sit under the text: the docked chat is narrow, and beside
    /// them the name of an outside tool would be cut off.
    pub(crate) stacked: bool,
    pub(crate) allow: &'static str,
    pub(crate) deny: &'static str,
}

impl PermissionView<'_> {
    /// Height of the band: one row, and one more for the details. Stacked,
    /// the sentence has two lines.
    pub(crate) fn height(&self) -> f32 {
        if self.stacked {
            return STACK_PAD_Y * 2.0 + DETAIL_ROW_H * 3.0 + GAP + BUTTON_H;
        }
        let details = if self.details.is_empty() {
            0.0
        } else {
            DETAIL_ROW_H
        };
        super::ai_chat_mcp_notice::MCP_NOTICE_ROW_HEIGHT + details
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
        stacked: !prompt.details.is_empty() && !state.editor_ui.chat_composer_only(),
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
    let y = if view.stacked {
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
        text_right: if view.stacked {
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

/// One line of the text, cut to `room`.
fn line(cx: &mut PaintCx<'_>, text: &str, room: f32, color: crate::Color, row: Rect) {
    let family = text_metrics::CHROME_FONT_FAMILY;
    let text = LabelWidths::measuring(&mut *cx.backend).fit(text, room, FONT_SIZE, family, 400);
    label(cx, &text, FONT_SIZE, color, row.origin.x + PAD_X, row);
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
    if view.stacked {
        let lines = LabelWidths::measuring(&mut *cx.backend).wrap(
            &view.sentence,
            room,
            FONT_SIZE,
            text_metrics::CHROME_FONT_FAMILY,
            400,
        );
        // Two lines at most, the second one cut when there is more; a
        // sentence that needs one keeps the text centred over the buttons.
        let rest = lines.get(1..).unwrap_or_default().join(" ");
        let first = if rest.is_empty() { 0.5 } else { 0.0 };
        let at = |n: f32| {
            let y = row.origin.y + STACK_PAD_Y + (first + n) * DETAIL_ROW_H;
            Rect::xywh(row.origin.x, y, row.size.x, DETAIL_ROW_H)
        };
        line(
            cx,
            lines.first().map_or("", String::as_str),
            room,
            theme.foreground,
            at(0.0),
        );
        let mut next = 1.0;
        if !rest.is_empty() {
            line(cx, &rest, room, theme.foreground, at(1.0));
            next = 2.0;
        }
        line(cx, view.details, room, theme.muted_foreground, at(next));
    } else if view.details.is_empty() {
        line(cx, &view.sentence, room, theme.foreground, row);
    } else {
        let top = row.origin.y + row.size.y / 2.0 - DETAIL_ROW_H;
        let at = |n: f32| {
            Rect::xywh(
                row.origin.x,
                top + n * DETAIL_ROW_H,
                row.size.x,
                DETAIL_ROW_H,
            )
        };
        line(cx, &view.sentence, room, theme.foreground, at(0.0));
        line(cx, view.details, room, theme.muted_foreground, at(1.0));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::test_family_gap_backend::FamilyGapBackend;

    fn view() -> PermissionView<'static> {
        PermissionView {
            sentence: "Let the agent delete layer “Hero”?".into(),
            details: "",
            stacked: false,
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

    /// The arguments get a line of their own: over the buttons' height, and
    /// never under them.
    #[test]
    fn the_arguments_take_a_second_line_inside_the_band() {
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
        assert!(details.origin.y < row.origin.y + row.size.y - 3.0);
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

        // The composer over the canvas is wide enough for one block.
        state.editor_ui.slides_panel.tab = de_editor_core::LeftPanelTab::Layers;
        assert!(!permission_view(&state).expect("a call waits").stacked);
    }
}
