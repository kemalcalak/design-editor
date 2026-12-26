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
use crate::{ChatActivity, ChatActivityStatus, ChatSessions, EditorState};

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
    /// Empty when the turn worked without saying anything.
    pub line: &'a str,
}

/// How a turn nobody watched ended, read once: it stands on the bar for
/// many frames, and a reply can be long.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyOutcome {
    /// Grows with every turn that ends, so the newest one is shown first.
    order: u64,
    /// What the turn held when it was read; a late write reads it again.
    stamp: TurnStamp,
    /// `None` for a turn that did nothing at all.
    said: Option<(ReplyNoticeKind, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TurnStamp {
    messages: usize,
    bytes: usize,
    calls: usize,
    answer_from: u32,
    steps: usize,
    failed: usize,
}

impl ChatSessions {
    /// Queue the active tab's draft. Whoever sends has moved on, so every
    /// notice of a finished turn goes, whichever tab it is in; a turn still
    /// running elsewhere keeps its mark.
    pub fn begin_send(&mut self) -> bool {
        let sent = self.active_mut().begin_send();
        if sent {
            for index in 0..self.tab_count() {
                if let Some(tab) = self.tab_mut(index).filter(|tab| !tab.is_working()) {
                    tab.reply_unseen = false;
                }
            }
        }
        sent
    }
}

impl EditorState {
    /// Send the draft. From the pill over the canvas the user stays there:
    /// the rail is left as it is, and the draft gives up focus so tool
    /// shortcuts and Escape belong to the canvas again, as after a send
    /// from Home. The pill has no Send while a turn runs, so Enter does not
    /// end that turn either: the draft waits.
    pub fn send_chat_draft(&mut self, now_ms: u64) -> bool {
        let over_canvas = self.editor_ui.chat_composer_only();
        if over_canvas && self.chat.is_working() {
            return false;
        }
        let sent = self.chat.begin_send();
        if sent && over_canvas {
            self.chat.blur_input(now_ms);
            self.chat.reply_unseen = true;
            self.editor_ui.close_chat_model_picker();
            self.editor_ui.close_chat_menus();
        }
        sent
    }

    /// Track which turns the user is watching and read the ones that ended.
    /// Hosts call it once per frame, before anything reads the chat; a
    /// running turn always paints frames.
    pub fn sync_reply_notice(&mut self) {
        let ui = &self.editor_ui;
        let watched = (ui.chat_pinned() && !ui.preview.mode && !ui.home.visible)
            .then(|| self.chat.active_index());
        for index in 0..self.chat.tab_count() {
            let newest = self
                .chat
                .tabs()
                .iter()
                .filter_map(|tab| tab.reply_outcome.as_ref())
                .map(|outcome| outcome.order)
                .max()
                .unwrap_or(0);
            let Some(tab) = self.chat.tab_mut(index) else {
                continue;
            };
            if watched == Some(index) {
                tab.reply_unseen = false;
            } else if tab.is_working() {
                tab.reply_unseen = true;
            }
            if !tab.reply_unseen || tab.is_working() {
                tab.reply_outcome = None;
                continue;
            }
            let stamp = stamp_of(last_turn(tab));
            let known = tab.reply_outcome.as_ref();
            if known.is_some_and(|outcome| outcome.stamp == stamp) {
                continue;
            }
            tab.reply_outcome = Some(ReplyOutcome {
                order: known.map_or(newest + 1, |outcome| outcome.order),
                stamp,
                said: outcome_of(last_turn(tab)).map(|(kind, line)| (kind, line.to_owned())),
            });
        }
    }

    /// The finished turn the pill should point at: the one that ended last,
    /// in any chat tab. `None` while the active chat works, because the bar
    /// then shows its step.
    pub fn reply_notice(&self) -> Option<ReplyNotice<'_>> {
        if self.chat.is_working() {
            return None;
        }
        self.chat
            .tabs()
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.reply_unseen && !tab.is_working())
            .filter_map(|(index, tab)| {
                let outcome = tab.reply_outcome.as_ref()?;
                let (kind, line) = outcome.said.as_ref()?;
                let notice = ReplyNotice {
                    tab: index,
                    kind: *kind,
                    line,
                };
                Some((outcome.order, notice))
            })
            .max_by_key(|(order, _)| *order)
            .map(|(_, notice)| notice)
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

fn last_turn(tab: &ChatState) -> &[ChatMessage] {
    let start = tab
        .messages
        .iter()
        .rposition(|message| message.role == ChatRole::User)
        .map_or(0, |index| index + 1);
    &tab.messages[start..]
}

fn stamp_of(turn: &[ChatMessage]) -> TurnStamp {
    let steps = || turn.iter().flat_map(|message| &message.activities);
    TurnStamp {
        messages: turn.len(),
        bytes: turn.iter().map(|message| message.content.len()).sum(),
        calls: turn.iter().map(|message| message.tool_calls.len()).sum(),
        answer_from: turn
            .iter()
            .map(|message| message.answer_from)
            .max()
            .unwrap_or(0),
        steps: steps().count(),
        failed: steps().filter(|step| is_error(step)).count(),
    }
}

fn is_error(step: &ChatActivity) -> bool {
    step.status == ChatActivityStatus::Error
}

fn outcome_of(turn: &[ChatMessage]) -> Option<(ReplyNoticeKind, &str)> {
    // The turn's own bubble answers. The ones after it belong to helpers it
    // started (sub-agents, one worker per screen), so they only speak when
    // it said nothing.
    let own = || {
        turn.iter()
            .filter(|message| message.design_worker_group.is_none())
    };
    let reply = own()
        .find(|message| lines(&message.content).next().is_some())
        .or_else(|| own().next())
        .or(turn.last())?;
    // The chat writes a failed turn as `error: <reason>`.
    if let Some(reason) = reply.content.trim_start().strip_prefix("error:") {
        let line = lines(reason).next().unwrap_or("error");
        return Some((ReplyNoticeKind::Error, line));
    }
    let answer = closing_words(reply);
    let first = lines(answer)
        .next()
        .or_else(|| lines(&reply.content).next());
    let failed_step = turn
        .iter()
        .flat_map(|message| &message.activities)
        .rfind(|step| is_error(step));
    let ended_badly = turn.iter().any(|message| message.failed)
        || failed_step.is_some()
            && turn
                .iter()
                .filter_map(|message| message.completion)
                .any(|done| done.failed > 0);
    let detail = failed_step.map(|step| {
        step.detail
            .as_deref()
            .and_then(|text| lines(text).next())
            .unwrap_or(step.title.as_str())
    });
    if ended_badly {
        return Some((ReplyNoticeKind::Error, first.or(detail).unwrap_or("error")));
    }
    // A step that failed on the way is no failure once the turn got past it.
    if let Some(detail) = detail.filter(|_| turn.iter().any(stopped_at_a_failure)) {
        return Some((ReplyNoticeKind::Error, detail));
    }
    if let Some(question) = lines(answer).last().filter(|line| is_question(line)) {
        return Some((ReplyNoticeKind::Question, question));
    }
    if let Some(line) = first {
        return Some((ReplyNoticeKind::Answer, line));
    }
    let worked = turn.iter().any(|message| {
        !message.tool_calls.is_empty()
            || !message.activities.is_empty()
            || !message.content.trim().is_empty()
    });
    // No words of its own: the bar says that it is done.
    worked.then_some((ReplyNoticeKind::Answer, ""))
}

/// Whether the last thing `message` did was fail: no later step worked and
/// it said nothing afterwards.
fn stopped_at_a_failure(message: &ChatMessage) -> bool {
    let Some(at) = message.activities.iter().rposition(is_error) else {
        return false;
    };
    let went_on = message.activities[at + 1..]
        .iter()
        .any(|step| step.status == ChatActivityStatus::Done);
    let from = message.activities[at].content_offset.unwrap_or(0) as usize;
    let after = message.content.get(from..).unwrap_or("");
    !went_on && lines(after).next().is_none()
}

/// What the reply says after its last tool call: a turn narrates each step
/// on the way, and only the end is the answer.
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
    let from = calls.chain(steps).max().unwrap_or(0).max(reply.answer_from) as usize;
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
