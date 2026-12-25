//! What the composer's bar says about a turn (#402): while an agent works,
//! the step it is on and how far through its plan that is when it has one;
//! after a turn nobody watched, one line of how it ended.

use super::ai_chat_tool_verbs::verb_for_tool;
use de_editor_core::chat::ChatState;
use de_editor_core::chat_reply_notice::ReplyNoticeKind;
use de_editor_core::{ChatActivityStatus, EditorState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RunStatus<'a> {
    /// The running step's own title; `None` until the turn names one.
    pub(crate) title: Option<&'a str>,
    pub(crate) detail: Option<&'a str>,
    /// `(step, steps)`, only for a turn that listed steps ahead of itself.
    /// An agent that reports each step as it starts it has no total, and
    /// "3 of 3" on every step would be a made-up one.
    pub(crate) progress: Option<(usize, usize)>,
}

/// The status of the turn streaming in `chat`, or `None` when none is.
pub(crate) fn run_status(chat: &ChatState) -> Option<RunStatus<'_>> {
    // Between two sub-agents no bubble streams for a frame; the bar stays.
    let streaming = chat.messages.iter().rev().find(|m| m.streaming);
    let last = || chat.messages.last().filter(|_| chat.is_working());
    let message = streaming.or_else(last)?;
    let steps = &message.activities;
    let current = steps
        .iter()
        .rposition(|step| step.status == ChatActivityStatus::Running);
    let Some(current) = current else {
        return Some(RunStatus {
            title: None,
            // The transcript names a tool call the same way.
            detail: message
                .tool_calls
                .last()
                .map(|call| verb_for_tool(&call.name)),
            progress: None,
        });
    };
    let planned = steps
        .iter()
        .any(|step| step.status == ChatActivityStatus::Pending);
    let step = &steps[current];
    Some(RunStatus {
        title: Some(step.title.as_str()),
        detail: step.detail.as_deref().filter(|detail| !detail.is_empty()),
        progress: planned.then_some((current + 1, steps.len())),
    })
}

/// How the last unseen turn ended, ready to paint on one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReplyLine {
    pub(crate) kind: ReplyNoticeKind,
    pub(crate) text: String,
}

pub(crate) fn reply_line(state: &EditorState) -> Option<ReplyLine> {
    if !state.editor_ui.chat_composer_only() {
        return None;
    }
    let notice = state.reply_notice()?;
    if notice.line.is_empty() {
        return Some(ReplyLine {
            kind: notice.kind,
            text: de_i18n::translate(state.editor_ui.locale, "workspace.phase.done").to_owned(),
        });
    }
    Some(ReplyLine {
        kind: notice.kind,
        // The bar has one style, so the inline markers go.
        text: super::ai_chat_transcript_richtext::parse_spans(notice.line)
            .into_iter()
            .map(|span| span.text)
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use de_editor_core::chat::ChatToolCall;
    use de_editor_core::{ChatActivity, ChatMessage};

    fn step(title: &str, status: ChatActivityStatus) -> ChatActivity {
        ChatActivity {
            id: title.into(),
            title: title.into(),
            detail: None,
            status,
            content_offset: None,
        }
    }

    fn working(activities: Vec<ChatActivity>) -> ChatState {
        let mut reply = ChatMessage::assistant("");
        reply.streaming = true;
        reply.activities = activities;
        let mut chat = ChatState::default();
        chat.messages.push(reply);
        chat
    }

    #[test]
    fn an_idle_chat_has_no_status() {
        let mut chat = ChatState::default();
        assert_eq!(run_status(&chat), None);
        chat.messages.push(ChatMessage::assistant("Done."));
        assert_eq!(run_status(&chat), None);
    }

    #[test]
    fn a_plan_counts_its_steps() {
        let chat = working(vec![
            step("Read", ChatActivityStatus::Done),
            step("Restyle", ChatActivityStatus::Running),
            step("Check", ChatActivityStatus::Pending),
        ]);
        let status = run_status(&chat).expect("a turn is streaming");
        assert_eq!(
            (status.title, status.progress),
            (Some("Restyle"), Some((2, 3)))
        );
    }

    #[test]
    fn steps_reported_as_they_start_claim_no_total() {
        let chat = working(vec![
            step("Read", ChatActivityStatus::Done),
            step("Restyle", ChatActivityStatus::Running),
        ]);
        let status = run_status(&chat).expect("a turn is streaming");
        assert_eq!((status.title, status.progress), (Some("Restyle"), None));
    }

    #[test]
    fn a_turn_without_steps_names_its_last_tool_call() {
        let mut chat = working(Vec::new());
        assert_eq!(run_status(&chat).and_then(|s| s.detail), None);
        chat.messages[0].tool_calls.push(ChatToolCall {
            name: "get_screenshot".into(),
            args: String::new(),
            content_offset: None,
        });
        assert_eq!(
            run_status(&chat).and_then(|s| s.detail),
            Some("Reviewed visuals")
        );
    }
}
