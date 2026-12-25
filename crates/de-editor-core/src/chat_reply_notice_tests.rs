//! A turn that ends while the chat is closed is noticed, once, and only
//! until the user has dealt with it.

use super::*;
use crate::chat::ModelEntry;
use crate::ChatActivity;

fn over_canvas() -> EditorState {
    let state = EditorState::new();
    assert!(state.editor_ui.chat_composer_only());
    state
}

/// Send `text`, let a frame pass, then end the turn with `reply`.
fn answer(state: &mut EditorState, reply: &str) {
    state.chat.set_input_text("Make it blue");
    assert!(state.send_chat_draft(0));
    state.sync_reply_notice();
    end(state, reply);
}

fn end(state: &mut EditorState, reply: &str) {
    state.chat.pending_send = None;
    let last = state.chat.messages.last_mut().expect("a reply bubble");
    last.content = reply.into();
    last.streaming = false;
    state.sync_reply_notice();
}

fn shown(state: &EditorState) -> Option<(ReplyNoticeKind, &str)> {
    state
        .reply_notice()
        .map(|notice| (notice.kind, notice.line))
}

#[test]
fn a_send_over_the_canvas_leaves_the_rail_and_gives_up_focus() {
    let mut state = over_canvas();
    let (open, tab) = (
        state.editor_ui.sidebar_open,
        state.editor_ui.slides_panel.tab,
    );
    state.chat.focused = true;
    state.chat.set_input_text("Make it blue");
    assert!(state.send_chat_draft(0));
    assert_eq!(state.editor_ui.sidebar_open, open);
    assert_eq!(state.editor_ui.slides_panel.tab, tab);
    assert!(!state.chat.focused);
    assert!(state.chat.input.text().is_empty());
    assert_eq!(shown(&state), None, "the bar shows the step meanwhile");
}

#[test]
fn a_send_in_the_open_chat_keeps_focus_and_raises_nothing() {
    let mut state = over_canvas();
    state.editor_ui.enter_chat_tab();
    state.chat.focused = true;
    state.chat.set_input_text("Make it blue");
    assert!(state.send_chat_draft(0));
    assert!(state.chat.focused);
    state.sync_reply_notice();
    end(&mut state, "Done.");
    state.editor_ui.sidebar_open = false;
    state.sync_reply_notice();
    assert_eq!(shown(&state), None, "it was read as it arrived");
}

#[test]
fn an_empty_draft_changes_nothing() {
    let mut state = over_canvas();
    state.chat.focused = true;
    assert!(!state.send_chat_draft(0));
    assert!(state.chat.focused && !state.chat.reply_unseen);
}

#[test]
fn answers_questions_and_errors_are_told_apart() {
    for (reply, kind, line) in [
        (
            "Done, it is blue.\n\nMore.",
            ReplyNoticeKind::Answer,
            "Done, it is blue.",
        ),
        ("## Summary\nBlue.", ReplyNoticeKind::Answer, "Summary"),
        ("- **Blue** now", ReplyNoticeKind::Answer, "**Blue** now"),
        (
            "```json\n{}\n```\nAdded it.",
            ReplyNoticeKind::Answer,
            "Added it.",
        ),
        (
            "<step title=\"x\">\nReading\n</step>\nAdded it.",
            ReplyNoticeKind::Answer,
            "Added it.",
        ),
        (
            "Two ways.\nWhich one?",
            ReplyNoticeKind::Question,
            "Which one?",
        ),
        (
            "两种方式。\n选哪一个？",
            ReplyNoticeKind::Question,
            "选哪一个？",
        ),
        ("error: 401 no key", ReplyNoticeKind::Error, "401 no key"),
        ("error: ", ReplyNoticeKind::Error, "error"),
    ] {
        let mut state = over_canvas();
        answer(&mut state, reply);
        assert_eq!(shown(&state), Some((kind, line)), "{reply:?}");
    }
}

#[test]
fn a_silent_turn_has_nothing_to_show_but_a_failed_step_does() {
    let mut state = over_canvas();
    answer(&mut state, "");
    assert_eq!(shown(&state), None);
    let last = state.chat.messages.last_mut().expect("a reply");
    last.activities.push(ChatActivity {
        id: "hero".into(),
        title: "Hero".into(),
        detail: Some("Connection closed".into()),
        status: ChatActivityStatus::Error,
        content_offset: None,
    });
    assert_eq!(
        shown(&state),
        Some((ReplyNoticeKind::Error, "Connection closed"))
    );
}

#[test]
fn a_design_turn_is_summed_up_by_its_last_words() {
    let mut state = over_canvas();
    let narration = "Looking at the page first.\n";
    answer(&mut state, &format!("{narration}The hero is bolder now."));
    let last = state.chat.messages.last_mut().expect("a reply");
    last.tool_calls.push(crate::chat::ChatToolCall {
        name: "update_node".into(),
        args: String::new(),
        content_offset: Some(narration.len() as u32),
    });
    assert_eq!(
        shown(&state),
        Some((ReplyNoticeKind::Answer, "The hero is bolder now."))
    );
}

#[test]
fn opening_sending_stopping_and_dismissing_clear_it() {
    type Clear = fn(&mut EditorState);
    let clear: [(&str, Clear); 4] = [
        ("open", |s| {
            s.editor_ui.enter_chat_tab();
            s.sync_reply_notice();
            s.editor_ui.sidebar_open = false;
        }),
        ("send", |s| {
            s.chat.set_input_text("And the footer");
            assert!(s.send_chat_draft(0));
        }),
        ("stop", |s| {
            s.chat.set_input_text("And the footer");
            assert!(s.send_chat_draft(0));
            s.sync_reply_notice();
            assert!(s.chat.stop_streaming());
            s.chat.messages.last_mut().expect("reply").content = "Half".into();
        }),
        ("dismiss", |s| assert!(s.dismiss_reply_notice())),
    ];
    for (name, clear) in clear {
        let mut state = over_canvas();
        answer(&mut state, "Done.");
        assert!(shown(&state).is_some());
        clear(&mut state);
        state.sync_reply_notice();
        assert_eq!(shown(&state), None, "{name}");
    }
}

#[test]
fn a_turn_started_in_the_open_chat_is_noticed_once_the_chat_is_closed() {
    let mut state = over_canvas();
    state.editor_ui.enter_chat_tab();
    state.chat.set_input_text("Make it blue");
    assert!(state.send_chat_draft(0));
    state.sync_reply_notice();
    state.editor_ui.sidebar_open = false;
    state.sync_reply_notice();
    end(&mut state, "Done.");
    assert_eq!(shown(&state), Some((ReplyNoticeKind::Answer, "Done.")));
}

#[test]
fn a_turn_in_another_chat_tab_is_noticed_too() {
    let mut state = over_canvas();
    state.chat.available_models = vec![ModelEntry::acp("a", "A")];
    answer(&mut state, "Done.");
    state.chat.new_tab();
    state.sync_reply_notice();
    assert_eq!(state.reply_notice().map(|notice| notice.tab), Some(0));
    assert!(state.dismiss_reply_notice());
    assert_eq!(state.reply_notice(), None);
}
