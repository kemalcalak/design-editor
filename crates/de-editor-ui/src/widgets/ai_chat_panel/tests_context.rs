//! Paint + hit-test coverage for the chat-context chrome (#398): the `@`
//! popup and the context panel, driven through the real panel so the
//! rects paint uses are the rects hit-test resolves.

use super::tests::{seed_available_model, PanelPaintBackend};
use super::*;
use crate::widgets::AIChatHit;
use de_editor_core::chat_mentions::{ChatMention, MentionKind};

fn agent_tab_state() -> EditorState {
    let mut s = EditorState::new();
    s.editor_ui.enter_chat_tab();
    seed_available_model(&mut s);
    s
}

fn panel_rect() -> Rect {
    Rect::xywh(0.0, 0.0, AI_CHAT_WIDTH, AI_CHAT_HEIGHT)
}

fn painted(s: &EditorState) -> PanelPaintBackend {
    let panel = AIChatPlaceholder::from_editor(s);
    let mut backend = PanelPaintBackend::default();
    panel.paint(
        &mut PaintCx {
            backend: &mut backend,
        },
        panel_rect(),
    );
    backend
}

#[test]
fn typing_at_paints_the_popup_and_its_rows_pick_their_mention() {
    let mut s = agent_tab_state();
    s.chat.project_files.files = vec!["brief.md".to_string()].into();
    s.chat.focused = true;
    s.chat.input.set_text("@bri");
    s.chat.input.set_caret(4, 0);
    s.sync_chat_mentions();
    let backend = painted(&s);
    let panel = AIChatPlaceholder::from_editor(&s);
    let menu = panel
        .mention_popup_bounds(panel_rect())
        .expect("popup open");
    let label = backend
        .texts
        .iter()
        .find(|(text, ..)| text == "brief.md")
        .expect("the file row is painted");
    assert!(menu.contains(label.3), "the row paints inside the popup");
    assert!(menu.origin.y + menu.size.y <= panel.composer_card(panel_rect()).origin.y);
    let row_point = Point2D::new(menu.origin.x + 40.0, menu.origin.y + 16.0);
    assert_eq!(
        panel.hit_test(panel_rect(), row_point),
        Some(AIChatHit::PickMention(0))
    );
    assert_eq!(panel.mention_hover_at(panel_rect(), row_point), Some(0));
}

fn centre(rect: Rect) -> Point2D {
    rect.origin + rect.size * 0.5
}

#[test]
fn the_plus_menu_ends_with_the_context_panel_and_lists_staged_items() {
    let mut s = agent_tab_state();
    s.editor_ui.chat_plus_menu_open = true;
    let panel = AIChatPlaceholder::from_editor(&s);
    let menu = panel.plus_menu_bounds(panel_rect()).expect("open menu");
    let last_row = Point2D::new(menu.origin.x + 40.0, menu.origin.y + menu.size.y - 20.0);
    assert_eq!(
        panel.hit_test(panel_rect(), last_row),
        Some(AIChatHit::ToggleContextPanel)
    );
    s.editor_ui.chat_plus_menu_open = false;

    s.chat.input.set_text("@Brief");
    s.chat.pending_mentions.push(ChatMention {
        kind: MentionKind::File,
        key: "brief.md".into(),
        label: "Brief".into(),
    });
    s.editor_ui.toggle_chat_context_panel();
    let backend = painted(&s);
    let texts: Vec<&str> = backend.texts.iter().map(|(t, ..)| t.as_str()).collect();
    assert!(texts.contains(&"In context"));
    // The tag column is capped at a share of the panel; this test backend
    // measures wide, so the tag may arrive ellipsized.
    assert!(texts.iter().any(|t| t.starts_with("Doc")), "{texts:?}");
    assert!(texts.contains(&"Brief"));
    // A press outside the open panel closes it.
    let panel = AIChatPlaceholder::from_editor(&s);
    assert_eq!(
        panel.hit_test(panel_rect(), Point2D::new(5.0, 60.0)),
        Some(AIChatHit::ToggleContextPanel)
    );
}

/// "@" stands between "+" and the model and types what it shows: the popup
/// opens on it, behind a space when the caret touches a word.
#[test]
fn the_at_button_starts_a_mention_in_both_densities() {
    use de_editor_core::chrome_metrics::ChromeDensity;
    for density in ChromeDensity::ALL {
        let mut s = agent_tab_state();
        s.editor_ui.chrome_density = density;
        s.chat.input.set_text("Use");
        s.chat.input.set_caret(3, 0);
        let panel = AIChatPlaceholder::from_editor(&s);
        let footer = panel.footer_layout(panel_rect());
        let button = footer.mention.expect("the docked composer has one");
        assert!(footer.plus.origin.x + footer.plus.size.x <= button.origin.x);
        assert!(button.origin.x + button.size.x <= footer.model.origin.x);
        let hit = panel.hit_test(panel_rect(), centre(button));
        assert_eq!(hit, Some(AIChatHit::InsertMention), "{density:?}");
        for _ in 0..2 {
            crate::widgets::chat_click_flow::apply_chat_hit(&mut s, AIChatHit::InsertMention, 0);
            assert_eq!(s.chat.input.text(), "Use @", "a second press adds nothing");
            assert!(s.chat.focused && s.chat.mention_popup.is_some());
        }
    }
}

/// A step's row follows the density, also when only the density changed
/// since the transcript was last laid out, and its press lands on it.
#[test]
fn step_rows_follow_the_density_through_the_transcript_cache() {
    use de_editor_core::chrome_metrics::ChromeDensity;
    let mut s = agent_tab_state();
    let mut message = de_editor_core::ChatMessage::assistant("Done.");
    message.tool_calls.push(de_editor_core::chat::ChatToolCall {
        name: "batch_design".into(),
        args: r#"{"args":{"dsl":"I()"}}"#.into(),
        content_offset: None,
    });
    s.chat.messages.push(message);
    for density in ChromeDensity::ALL {
        s.editor_ui.chrome_density = density;
        let panel = AIChatPlaceholder::from_editor(&s);
        let body = panel.body_rect(panel_rect());
        let toggles = |y: f32| {
            matches!(
                panel.hit_test(panel_rect(), body.origin + Point2D::new(60.0, y)),
                Some(AIChatHit::SetToolCallCardExpanded(..))
            )
        };
        let row_h = density.metrics().chat_step_height;
        assert!(toggles(1.0) && toggles(row_h - 1.0), "{density:?}");
        assert!(!toggles(row_h + 1.0), "{density:?}");
    }
}

/// The docked chat's glyph buttons say what they are once the pointer rests.
#[test]
fn a_resting_pointer_names_the_docked_buttons() {
    use de_editor_core::{ChatFooterButton, ChatHeaderButton};
    let mut s = agent_tab_state();
    for (header, footer, name) in [
        (
            Some(ChatHeaderButton::SessionMenu),
            None,
            "composer.earlier",
        ),
        (Some(ChatHeaderButton::NewChat), None, "ai.newChat"),
        (None, Some(ChatFooterButton::Mention), "chat.mention.insert"),
    ] {
        s.editor_ui.chat_header_hover = header;
        s.editor_ui.chat_footer_hover = footer;
        s.editor_ui.chat_button_hover_since_ms = Some(0);
        let named = |now_ms: u64| {
            let mut backend = PanelPaintBackend::default();
            AIChatPlaceholder::from_editor_at(&s, now_ms).paint(
                &mut PaintCx {
                    backend: &mut backend,
                },
                panel_rect(),
            );
            let name = translate(&s.editor_ui, name);
            backend.texts.iter().any(|(text, ..)| text == name)
        };
        assert!(!named(0) && named(5_000), "{name}");
    }
}
