//! The size of the chat's own text (Settings, Agent, "Chat text size",
//! #402): the messages and the draft under them. Labels and controls keep
//! the density's sizes.
//!
//! The transcript is laid out, painted and hit-tested by free functions that
//! share these few sizes, so the panel enters the size with its density
//! ([`AIChatPlaceholder::density_scope`]) and they read it here. Anything
//! kept between frames has to carry [`current`] in its key.
//!
//! [`AIChatPlaceholder::density_scope`]: super::ai_chat_panel::AIChatPlaceholder

use std::cell::Cell;
use std::marker::PhantomData;

use de_editor_core::editor_prefs::ChatTextSize;

/// Text size the density metrics and [`CHAR_UNIT_PX`] are written for.
const SMALL_FONT: f32 = 13.0;
/// Approximate px of one wrap unit at [`SMALL_FONT`].
const CHAR_UNIT_PX: f32 = 6.3;

thread_local! {
    static ACTIVE: Cell<ChatTextSize> = const { Cell::new(ChatTextSize::Small) };
}

pub(crate) fn current() -> ChatTextSize {
    ACTIVE.get()
}

/// Points over the small size, for the messages and the draft alike.
pub(crate) fn extra() -> f32 {
    match current() {
        ChatTextSize::Small => 0.0,
        ChatTextSize::Medium => 1.0,
        ChatTextSize::Large => 3.0,
    }
}

/// Size of a message's text.
pub(crate) fn body_font() -> f32 {
    SMALL_FONT + extra()
}

/// Height of one wrapped line of a message.
pub(crate) fn line_h() -> f32 {
    match current() {
        ChatTextSize::Small => 20.0,
        ChatTextSize::Medium => 22.0,
        ChatTextSize::Large => 25.0,
    }
}

/// Where a line's baseline sits below its top.
pub(crate) fn line_baseline() -> f32 {
    11.0 + extra()
}

/// Approximate px per wrap *unit*; drives the unit budget of `wrap_units`.
pub(crate) fn char_unit_px() -> f32 {
    CHAR_UNIT_PX * body_font() / SMALL_FONT
}

/// Lay the chat out at `size` until the returned scope drops.
#[must_use = "the size applies only while the scope is alive"]
pub(crate) fn enter(size: ChatTextSize) -> ChatTextScope {
    ChatTextScope {
        previous: ACTIVE.replace(size),
        _this_thread: PhantomData,
    }
}

/// Restores the previous size on drop, so scopes nest.
pub(crate) struct ChatTextScope {
    previous: ChatTextSize,
    /// The restore must run on the thread that entered.
    _this_thread: PhantomData<*const ()>,
}

impl Drop for ChatTextScope {
    fn drop(&mut self) {
        ACTIVE.set(self.previous);
    }
}

#[cfg(test)]
#[path = "ai_chat_text_size_tests.rs"]
mod tests;
