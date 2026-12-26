//! Interactions-section edits (#154): the trigger / action / transition
//! vocabulary the right panel authors, and the `EditorState` writers
//! behind it.
//!
//! Every write rebuilds the node's whole `events` block and applies it
//! through `EditorCommand::PatchNodeData`. `PatchNodeData` is a shallow
//! merge, so a patch of `{"events":{"onTap":…}}` would replace the block
//! and silently drop sibling handlers (`onChange`, `onSwipe`, …); writing
//! the full block keeps them.
//!
//! Undo: the panel arms are listed in `updates_document`, so the host
//! snapshots history around each write and drops a no-op.
//!
//! [`InteractionMenuTarget`] is popover state, not an edit; it lives here
//! so `EditorUiState` (core) can hold it next to the trigger vocabulary.

use crate::pen_node_ext::PenNodeExt;
use crate::state::EditorState;
use crate::EditorCommand;
use jian_ops_schema::events::{Action, ActionList, EventHandlers};

/// The gestures the panel authors, in the order the section lists them.
/// Each maps onto the handler key the preview runtime fires for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InteractionTrigger {
    /// `onTap`.
    Tap,
    /// `onHoverEnter` (pointer devices only in Preview).
    Hover,
    /// `onLongPress`.
    LongPress,
}

impl InteractionTrigger {
    pub const ALL: [InteractionTrigger; 3] = [
        InteractionTrigger::Tap,
        InteractionTrigger::Hover,
        InteractionTrigger::LongPress,
    ];

    /// The canonical `events` key, as `jian-core`'s `handler_key` names it.
    pub fn handler_key(self) -> &'static str {
        match self {
            InteractionTrigger::Tap => "onTap",
            InteractionTrigger::Hover => "onHoverEnter",
            InteractionTrigger::LongPress => "onLongPress",
        }
    }

    /// The authored actions for this trigger, if any.
    /// The MCP spelling (`tap`, `hover`, `long_press`).
    pub fn wire_name(self) -> &'static str {
        match self {
            InteractionTrigger::Tap => "tap",
            InteractionTrigger::Hover => "hover",
            InteractionTrigger::LongPress => "long_press",
        }
    }

    /// Parse the MCP spelling; the handler key (`onTap`) is accepted too.
    pub fn from_wire(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|t| t.wire_name() == name || t.handler_key() == name)
    }

    pub fn actions(self, handlers: &EventHandlers) -> Option<&ActionList> {
        match self {
            InteractionTrigger::Tap => handlers.on_tap.as_ref(),
            InteractionTrigger::Hover => handlers.on_hover_enter.as_ref(),
            InteractionTrigger::LongPress => handlers.on_long_press.as_ref(),
        }
    }

    pub(crate) fn slot(self, handlers: &mut EventHandlers) -> &mut Option<ActionList> {
        match self {
            InteractionTrigger::Tap => &mut handlers.on_tap,
            InteractionTrigger::Hover => &mut handlers.on_hover_enter,
            InteractionTrigger::LongPress => &mut handlers.on_long_press,
        }
    }
}

/// Which navigate verb an action uses. The verb is also the screen
/// transition Preview plays: `push` slides the next screen in (and Back
/// returns), `replace` cross-fades without growing the route stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavigateVerb {
    Push,
    Replace,
}

impl NavigateVerb {
    pub fn as_str(self) -> &'static str {
        match self {
            NavigateVerb::Push => "push",
            NavigateVerb::Replace => "replace",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "push" => Some(NavigateVerb::Push),
            "replace" => Some(NavigateVerb::Replace),
            _ => None,
        }
    }
}

/// What the shared Interactions / Motion popover is showing. One
/// popover serves every row so the hosts' existing hit, hover and
/// dismiss routing covers all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InteractionMenuTarget {
    /// The header "+": the triggers not authored yet, then "Animation".
    #[default]
    AddTrigger,
    /// One trigger's actions (Navigate to … / Scroll to … / Open URL /
    /// Back / Change to … / Remove). Also used for a trigger just picked
    /// from `AddTrigger` that has no row yet.
    Trigger(InteractionTrigger),
    /// The animated-property list of the Motion row at this index.
    MotionProperty(usize),
    /// The trigger list (On load / In view / On hover / On tap) of the
    /// Motion row at this index (#155).
    MotionTrigger(usize),
    /// The easing list of the node-level `transition` row.
    TransitionEasing,
    /// The values of axis `index` of the selected variant instance (#368).
    VariantAxis(usize),
    /// The components slot `slot` of the selected instance may add (#376),
    /// a list too long to show at once by the page.
    SlotContent { slot: usize, page: usize },
    /// The frames `trigger`'s overlay can show (#372); `swap` writes a
    /// `swap_overlay`, else an `open_overlay`.
    OverlayTarget {
        trigger: InteractionTrigger,
        swap: bool,
    },
    /// The end shapes of the Stroke section's Start (`end: false`) or End
    /// (`end: true`) dropdown on an open stroke (#389).
    StrokeEnd { end: bool },
    /// The width profiles of the Stroke section's Width dropdown on a line
    /// or path (#389).
    StrokeProfile,
    /// Fixed / Fill / Hug for the width (`width: true`) or the height, from
    /// the mode shown inside that size field (#402).
    Sizing { width: bool },
}

/// The action an Interactions edit writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InteractionActionEdit {
    /// Navigate to a `/`-rooted screen path.
    Navigate { path: String },
    /// `pop`: back to the previous screen.
    Back,
    /// `scroll_to` the section (a node on the same page) with this id.
    ScrollTo { target: String },
    /// `open_url` with this address (empty until the URL row is filled).
    OpenUrl { url: String },
    /// `open_overlay` of the frame with this id (#372). A trigger that
    /// already opens an overlay keeps its position, dim and animation.
    OpenOverlay { target: String },
    /// `swap_overlay` to the frame with this id.
    SwapOverlay { target: String },
    /// `close_overlay`.
    CloseOverlay,
}

/// A navigate action body: the JSON string VALUE `"\"/path\""`, the
/// Tier-1 expression source of a string literal — the same encoding
/// `de-orchestrator::wire_screen_navigation` writes.
pub fn navigate_action(verb: NavigateVerb, path: &str) -> Action {
    let body = serde_json::to_string(path).unwrap_or_default();
    let mut map = std::collections::BTreeMap::new();
    map.insert(verb.as_str().to_string(), serde_json::Value::String(body));
    Action(map)
}

/// The back (`pop`) action.
pub fn pop_action() -> Action {
    let mut map = std::collections::BTreeMap::new();
    map.insert("pop".to_string(), serde_json::Value::Null);
    Action(map)
}

/// The section-link action: scroll the page so the node `target`
/// meets the top — the shape `wire_web_nav_links` writes (#153).
pub fn scroll_to_action(target: &str) -> Action {
    scroll_to_action_aligned(target, "start")
}

/// A `scroll_to` with an explicit alignment (`start`, `center`, `end`,
/// `nearest`; MCP `set_interaction`).
pub fn scroll_to_action_aligned(target: &str, alignment: &str) -> Action {
    let mut map = std::collections::BTreeMap::new();
    map.insert(
        "scroll_to".to_string(),
        serde_json::json!({ "target": target, "alignment": alignment }),
    );
    Action(map)
}

/// The open-URL action. `url` is stored as a quoted string-literal
/// expression (the same encoding as a navigate path), so any text the
/// user types stays a literal rather than an expression.
pub fn open_url_action(url: &str) -> Action {
    let literal = serde_json::to_string(url).unwrap_or_default();
    let mut map = std::collections::BTreeMap::new();
    map.insert(
        "open_url".to_string(),
        serde_json::json!({ "url": literal }),
    );
    Action(map)
}

/// The address an `open_url` body holds, with a string-literal quote
/// pair stripped (`"\"https://x\""` → `https://x`). Any other shape
/// (an expression) shows as written.
pub fn open_url_of(body: &serde_json::Value) -> Option<String> {
    let url = body.get("url")?.as_str()?;
    Some(unquote_literal(url))
}

/// Strip one matching `"…"` / `'…'` pair, decoding a JSON-quoted
/// literal. Anything else is returned unchanged.
pub fn unquote_literal(source: &str) -> String {
    if source.len() >= 2 && source.starts_with('"') && source.ends_with('"') {
        if let Ok(decoded) = serde_json::from_str::<String>(source) {
            return decoded;
        }
    }
    source
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .unwrap_or(source)
        .to_string()
}

/// The verb of a trigger's single navigate action, if that is what it holds.
pub fn single_navigate_verb(actions: Option<&ActionList>) -> Option<NavigateVerb> {
    match actions.map(Vec::as_slice) {
        Some([only]) => only
            .single()
            .and_then(|(key, _)| NavigateVerb::from_key(key)),
        _ => None,
    }
}

/// The patch JSON writing `handlers` as the node's whole `events` block,
/// or removing the block when nothing is left in it. `None` when the
/// block does not serialize: the edit is refused rather than writing
/// `null` over every handler.
pub fn events_patch_json(handlers: &EventHandlers) -> Option<String> {
    if *handlers == EventHandlers::default() {
        return Some(r#"{"events":null}"#.to_string());
    }
    let value = serde_json::to_value(handlers).ok()?;
    Some(serde_json::json!({ "events": value }).to_string())
}

impl EditorState {
    /// Set `trigger`'s actions on the anchor node to the single `edit`.
    /// A navigate keeps the verb (transition) the trigger already had
    /// and defaults to `replace`, the verb the generation pipeline wires.
    pub fn set_selected_interaction_action(
        &mut self,
        trigger: InteractionTrigger,
        edit: &InteractionActionEdit,
    ) -> bool {
        self.edit_selected_events(|handlers| {
            let action = match edit {
                InteractionActionEdit::Navigate { path } => {
                    let verb = single_navigate_verb(trigger.actions(handlers))
                        .unwrap_or(NavigateVerb::Replace);
                    navigate_action(verb, path)
                }
                InteractionActionEdit::Back => pop_action(),
                InteractionActionEdit::ScrollTo { target } => scroll_to_action(target),
                InteractionActionEdit::OpenUrl { url } => open_url_action(url),
                InteractionActionEdit::OpenOverlay { target } => {
                    crate::overlay_edit::open_overlay_keeping(trigger.actions(handlers), target)
                }
                InteractionActionEdit::SwapOverlay { target } => {
                    crate::overlay_edit::swap_overlay_keeping(trigger.actions(handlers), target)
                }
                InteractionActionEdit::CloseOverlay => {
                    crate::overlay_action::OverlayAction::Close.to_action()
                }
            };
            *trigger.slot(handlers) = Some(vec![action]);
            true
        })
    }

    /// Switch `trigger`'s single navigate action to `verb`, keeping its
    /// target. No-op (false) when the trigger holds anything else.
    pub fn set_selected_interaction_verb(
        &mut self,
        trigger: InteractionTrigger,
        verb: NavigateVerb,
    ) -> bool {
        self.edit_selected_events(|handlers| {
            let slot = trigger.slot(handlers);
            let Some([only]) = slot.as_deref() else {
                return false;
            };
            let Some((key, body)) = only.single() else {
                return false;
            };
            if NavigateVerb::from_key(key).is_none() || key == verb.as_str() {
                return false;
            }
            let mut map = std::collections::BTreeMap::new();
            map.insert(verb.as_str().to_string(), body.clone());
            *slot = Some(vec![Action(map)]);
            true
        })
    }

    /// Set the address of `trigger`'s single `open_url` action. No-op
    /// (false) when the trigger holds anything else or nothing changes.
    pub fn set_selected_interaction_url(&mut self, trigger: InteractionTrigger, url: &str) -> bool {
        self.edit_selected_events(|handlers| {
            let slot = trigger.slot(handlers);
            let Some([only]) = slot.as_deref() else {
                return false;
            };
            match only.single() {
                Some(("open_url", body)) if open_url_of(body).as_deref() != Some(url) => {}
                _ => return false,
            }
            *slot = Some(vec![open_url_action(url)]);
            true
        })
    }

    /// Move `from`'s actions to `to` in place (Tap → Hover keeps the
    /// action). Refused when `to` already has actions, so nothing is
    /// overwritten.
    pub fn move_selected_interaction(
        &mut self,
        from: InteractionTrigger,
        to: InteractionTrigger,
    ) -> bool {
        if from == to {
            return false;
        }
        self.edit_selected_events(|handlers| {
            if to
                .actions(handlers)
                .is_some_and(|actions| !actions.is_empty())
            {
                return false;
            }
            let Some(actions) = from.slot(handlers).take() else {
                return false;
            };
            *to.slot(handlers) = Some(actions);
            true
        })
    }

    /// Remove every action of `trigger`; the `events` block goes away
    /// when nothing else is left in it.
    pub fn remove_selected_interaction(&mut self, trigger: InteractionTrigger) -> bool {
        self.edit_selected_events(|handlers| trigger.slot(handlers).take().is_some())
    }

    /// Run `edit` on a copy of the anchor's `events` block and write the
    /// result when `edit` reports a change.
    pub(crate) fn edit_selected_events(
        &mut self,
        edit: impl FnOnce(&mut EventHandlers) -> bool,
    ) -> bool {
        let node_id = self.selection.anchor.clone();
        if !node_id.is_real() || !self.is_editable(&node_id) {
            return false;
        }
        let Some(node) = self.selected_node() else {
            return false;
        };
        let handlers = node.events().cloned().unwrap_or_default();
        self.write_events(node_id, handlers, edit)
    }

    /// Run `edit` on a copy of `node_id`'s `events` block (a node of the
    /// active page, or the display node an instance-write scope swapped
    /// in) and write the whole block back when `edit` reports a change.
    pub(crate) fn edit_node_events(
        &mut self,
        node_id: &crate::NodeId,
        edit: impl FnOnce(&mut EventHandlers) -> bool,
    ) -> bool {
        if !node_id.is_real() || !self.is_editable(node_id) {
            return false;
        }
        let Some(node) = crate::walkers::find_node(self.active_children(), node_id) else {
            return false;
        };
        let handlers = node.events().cloned().unwrap_or_default();
        self.write_events(node_id.clone(), handlers, edit)
    }

    fn write_events(
        &mut self,
        node_id: crate::NodeId,
        mut handlers: EventHandlers,
        edit: impl FnOnce(&mut EventHandlers) -> bool,
    ) -> bool {
        if !edit(&mut handlers) {
            return false;
        }
        let Some(patch_json) = events_patch_json(&handlers) else {
            return false;
        };
        self.apply(EditorCommand::PatchNodeData {
            node_id,
            patch_json,
            page_id: None,
        })
    }
}

#[cfg(test)]
#[path = "interaction_edit_tests.rs"]
mod tests;
