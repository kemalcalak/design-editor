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

/// The bubble of the turn, to write to after it ended.
fn reply(state: &mut EditorState) -> &mut ChatMessage {
    state.chat.messages.last_mut().expect("a reply bubble")
}

fn step(status: ChatActivityStatus, detail: Option<&str>, offset: Option<u32>) -> ChatActivity {
    ChatActivity {
        id: "hero".into(),
        title: "Hero".into(),
        detail: detail.map(Into::into),
        status,
        content_offset: offset,
    }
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
    let failed = step(ChatActivityStatus::Error, Some("Connection closed"), None);
    reply(&mut state).activities.push(failed);
    state.sync_reply_notice();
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
    state.sync_reply_notice();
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

#[test]
fn a_turn_that_only_worked_says_that_it_is_done() {
    let mut state = over_canvas();
    answer(&mut state, "```json\n{}\n```");
    assert_eq!(shown(&state), Some((ReplyNoticeKind::Answer, "")));
    let mut state = over_canvas();
    answer(&mut state, "");
    let done = step(ChatActivityStatus::Done, None, None);
    reply(&mut state).activities.push(done);
    state.sync_reply_notice();
    assert_eq!(shown(&state), Some((ReplyNoticeKind::Answer, "")));
}

#[test]
fn a_step_the_turn_got_past_is_no_failure() {
    let narration = "Looking at the page first.\n";
    let text = format!("{narration}The hero is bolder now.");
    let at = Some(narration.len() as u32);
    let failed = || step(ChatActivityStatus::Error, Some("No such node"), at);
    for steps in [
        vec![failed(), step(ChatActivityStatus::Done, None, at)],
        vec![failed()],
    ] {
        let mut state = over_canvas();
        answer(&mut state, &text);
        reply(&mut state).activities = steps;
        state.sync_reply_notice();
        assert_eq!(
            shown(&state),
            Some((ReplyNoticeKind::Answer, "The hero is bolder now."))
        );
    }
    // Nothing worked and nothing was said after it.
    let mut state = over_canvas();
    answer(&mut state, narration);
    reply(&mut state).activities = vec![failed()];
    state.sync_reply_notice();
    assert_eq!(
        shown(&state),
        Some((ReplyNoticeKind::Error, "No such node"))
    );
}

#[test]
fn a_design_with_failed_sections_is_a_failure_whatever_it_says() {
    let mut state = over_canvas();
    answer(&mut state, "1 section designed, 1 failed.");
    let last = reply(&mut state);
    last.activities = vec![
        step(ChatActivityStatus::Error, Some("Timed out"), Some(0)),
        step(ChatActivityStatus::Done, None, Some(0)),
    ];
    last.completion = Some(crate::ChatCompletion {
        succeeded: 1,
        failed: 1,
        nodes: 4,
    });
    state.sync_reply_notice();
    let line = "1 section designed, 1 failed.";
    assert_eq!(shown(&state), Some((ReplyNoticeKind::Error, line)));
}

#[test]
fn a_replaced_reply_is_read_from_its_start() {
    let mut state = over_canvas();
    answer(&mut state, "Looking at the page first.");
    let last = reply(&mut state);
    last.activities = vec![step(ChatActivityStatus::Error, None, Some(9))];
    last.answer_from = 12;
    last.failed = true;
    last.replace_content("The usage limit is reached. Try again later.".into());
    state.sync_reply_notice();
    let line = "The usage limit is reached. Try again later.";
    assert_eq!(shown(&state), Some((ReplyNoticeKind::Error, line)));
}

#[test]
fn a_plain_turn_is_summed_up_by_what_follows_its_last_tool_call() {
    let mut state = over_canvas();
    let narration = "Reading the page. ";
    answer(&mut state, &format!("{narration}\nIt has three cards."));
    reply(&mut state).answer_from = narration.len() as u32;
    state.sync_reply_notice();
    let line = "It has three cards.";
    assert_eq!(shown(&state), Some((ReplyNoticeKind::Answer, line)));
}

#[test]
fn the_turns_own_words_come_before_its_helpers() {
    let mut state = over_canvas();
    answer(&mut state, "Three agents share the screens.");
    let helper = ChatMessage::assistant("Kiki's part is done.");
    state.chat.messages.push(helper);
    state.sync_reply_notice();
    let line = "Three agents share the screens.";
    assert_eq!(shown(&state), Some((ReplyNoticeKind::Answer, line)));
    let own = state.chat.messages.len() - 2;
    state.chat.messages[own].content.clear();
    state.sync_reply_notice();
    let line = "Kiki's part is done.";
    assert_eq!(shown(&state), Some((ReplyNoticeKind::Answer, line)));
}

#[test]
fn nothing_shows_between_two_helpers() {
    let mut state = over_canvas();
    answer(&mut state, "Three agents share the screens.");
    state.chat.agents_running = (1, 2);
    state.sync_reply_notice();
    assert_eq!(shown(&state), None);
    state.chat.agents_running = (0, 0);
    state.sync_reply_notice();
    assert!(shown(&state).is_some());
}

#[test]
fn the_turn_that_ended_last_is_shown_and_a_send_clears_them_all() {
    let mut state = over_canvas();
    for name in ["first", "second", "third"] {
        if name != "first" {
            state.chat.new_tab();
        }
        state.chat.messages.push(ChatMessage::user(name));
        state.chat.messages.push(ChatMessage::assistant_streaming());
    }
    state.sync_reply_notice();
    for index in [2, 0, 1] {
        let tab = state.chat.tab_mut(index).expect("a tab");
        let last = tab.messages.last_mut().expect("a reply bubble");
        last.content = format!("Tab {index}.");
        last.streaming = false;
        state.sync_reply_notice();
        let line = format!("Tab {index}.");
        assert_eq!(shown(&state).map(|(_, line)| line), Some(line.as_str()));
    }
    state.chat.new_tab();
    state.chat.set_input_text("Next");
    assert!(state.send_chat_draft(0));
    end(&mut state, "Done.");
    assert!(state.dismiss_reply_notice());
    state.sync_reply_notice();
    assert_eq!(shown(&state), None, "no old notice comes back");
}
