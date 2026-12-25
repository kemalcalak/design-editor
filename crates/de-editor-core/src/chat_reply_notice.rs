//! How a turn that ended out of sight is noticed (#402).
//!
//! A request sent from the pill over the canvas leaves the chat closed, and
//! the chat can also be closed while a turn runs. [`ChatState::reply_unseen`]
//! remembers that such a turn was running, so once it ends the pill's bar
//! says how: the reply's first line, its question or its error. Opening the
//! chat, sending again, stopping the turn or dismissing the bar clears it.
//!
//! The flag follows the transcript instead of an "it ended" event, because
//! a turn ends in many places (plain chat, the design loop, its workers, a
//! provider that could not start).

use crate::chat::{ChatMessage, ChatRole, ChatState};
use crate::{ChatActivityStatus, EditorState};

/// Longest line the notice keeps; the bar cuts it to its width anyway.
const MAX_CHARS: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyNoticeKind {
    Answer,
    /// The reply ends by asking the user something.
    Question,
    Error,
}

/// The line that stands for a finished turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplyNotice<'a> {
    /// The chat tab it belongs to: a turn keeps running in its own tab
    /// while another one is on show.
    pub tab: usize,
    pub kind: ReplyNoticeKind,
    /// One line of the reply, block markers removed, inline ones left.
    pub line: &'a str,
}

impl EditorState {
    /// Send the draft. From the pill over the canvas the user stays there:
    /// the rail is left as it is, and the draft gives up focus so tool
    /// shortcuts and Escape belong to the canvas again, as after a send
    /// from Home.
    pub fn send_chat_draft(&mut self, now_ms: u64) -> bool {
        let over_canvas = self.editor_ui.chat_composer_only();
        let sent = self.chat.begin_send();
        if sent && over_canvas {
            self.chat.blur_input(now_ms);
            self.chat.reply_unseen = true;
            self.editor_ui.close_chat_model_picker();
            self.editor_ui.close_chat_menus();
        }
        sent
    }

    /// Track which turns the user is watching. Hosts call it once per frame,
    /// before anything reads the chat; a running turn always paints frames.
    pub fn sync_reply_notice(&mut self) {
        let ui = &self.editor_ui;
        let watched = (ui.chat_pinned() && !ui.preview.mode && !ui.home.visible)
            .then(|| self.chat.active_index());
        for index in 0..self.chat.tab_count() {
            let Some(tab) = self.chat.tab_mut(index) else {
                continue;
            };
            if watched == Some(index) {
                tab.reply_unseen = false;
            } else if tab.has_streaming_turn() {
                tab.reply_unseen = true;
            }
        }
    }

    /// The finished turn the pill should point at: the active chat's, else
    /// the latest other one's. `None` while the active chat works, because
    /// the bar then shows its step.
    pub fn reply_notice(&self) -> Option<ReplyNotice<'_>> {
        if self.chat.has_streaming_turn() {
            return None;
        }
        let active = self.chat.active_index();
        let tabs = self.chat.tabs();
        std::iter::once(active)
            .chain((0..tabs.len()).rev().filter(|index| *index != active))
            .find_map(|index| notice_of(index, &tabs[index]))
    }

    /// Put the shown notice away. Returns whether there was one.
    pub fn dismiss_reply_notice(&mut self) -> bool {
        let Some(tab) = self.reply_notice().map(|notice| notice.tab) else {
            return false;
        };
        if let Some(tab) = self.chat.tab_mut(tab) {
            tab.reply_unseen = false;
        }
        true
    }
}

fn notice_of(index: usize, tab: &ChatState) -> Option<ReplyNotice<'_>> {
    if !tab.reply_unseen || tab.has_streaming_turn() {
        return None;
    }
    let start = tab
        .messages
        .iter()
        .rposition(|message| message.role == ChatRole::User)
        .map_or(0, |index| index + 1);
    let turn = &tab.messages[start..];
    // Worker bubbles report one screen each; the turn's own bubble answers.
    let reply = turn
        .iter()
        .rev()
        .find(|message| message.design_worker_group.is_none())
        .or(turn.last())?;
    let failed_step = turn
        .iter()
        .flat_map(|message| &message.activities)
        .rev()
        .find(|step| step.status == ChatActivityStatus::Error);
    let notice = |kind, line| ReplyNotice {
        tab: index,
        kind,
        line,
    };
    // The chat writes a failed turn as `error: <reason>`.
    if let Some(reason) = reply.content.trim_start().strip_prefix("error:") {
        let line = lines(reason).next().unwrap_or("error");
        return Some(notice(ReplyNoticeKind::Error, line));
    }
    let answer = closing_words(reply);
    let first = lines(answer)
        .next()
        .or_else(|| lines(&reply.content).next());
    if let Some(step) = failed_step {
        let detail = step.detail.as_deref().and_then(|text| lines(text).next());
        return Some(notice(
            ReplyNoticeKind::Error,
            first.or(detail).unwrap_or(step.title.as_str()),
        ));
    }
    if let Some(question) = lines(answer).last().filter(|line| is_question(line)) {
        return Some(notice(ReplyNoticeKind::Question, question));
    }
    first.map(|line| notice(ReplyNoticeKind::Answer, line))
}

/// What the reply says after its last tool call: a design turn narrates
/// each step on the way, and only the end is the answer.
fn closing_words(reply: &ChatMessage) -> &str {
    let content = reply.content.as_str();
    let calls = reply
        .tool_calls
        .iter()
        .filter_map(|call| call.content_offset);
    let steps = reply
        .activities
        .iter()
        .filter_map(|step| step.content_offset);
    let from = calls.chain(steps).max().unwrap_or(0) as usize;
    let rest = content.get(from..).unwrap_or(content);
    if lines(rest).next().is_some() {
        rest
    } else {
        content
    }
}

fn is_question(line: &str) -> bool {
    line.trim_end_matches(['*', '_', '`', ')', '"', '”', ' '])
        .ends_with(['?', '？', '؟'])
}

/// The lines a reader sees as prose: no code, no progress markup, no rules,
/// and no heading, list or quote marker in front.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    let mut in_code = false;
    let mut in_step = false;
    text.lines().filter_map(move |line| {
        let line = line.trim();
        if line.starts_with("```") {
            in_code = !in_code;
            return None;
        }
        if in_code {
            return None;
        }
        if in_step || line.starts_with("<step") {
            in_step = !line.contains("</step>");
            return None;
        }
        if line.starts_with('<') {
            return None;
        }
        let line = line
            .trim_start_matches(['#', '>', '-', '*', '•', ' '])
            .trim();
        // `**Bold** start` lost its opening marker above; give it back.
        let line = restore_bold(text, line);
        let has_words = line.chars().any(char::is_alphanumeric);
        has_words.then(|| cut(line))
    })
}

/// `line` with the `**` right before it in `text`, when that pair opens a
/// bold run the line closes.
fn restore_bold<'a>(text: &'a str, line: &'a str) -> &'a str {
    let start = line.as_ptr() as usize - text.as_ptr() as usize;
    let opened = text[..start].ends_with("**") && line.matches("**").count() % 2 == 1;
    if opened {
        &text[start - 2..start + line.len()]
    } else {
        line
    }
}

fn cut(line: &str) -> &str {
    line.char_indices()
        .nth(MAX_CHARS)
        .map_or(line, |(end, _)| &line[..end])
}

#[cfg(test)]
#[path = "chat_reply_notice_tests.rs"]
mod tests;
