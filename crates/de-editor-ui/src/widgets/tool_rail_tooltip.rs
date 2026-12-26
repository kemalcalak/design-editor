//! The tool rail's hover tooltips (#402): what a glyph is, its key, and on
//! a slot that a right press lists the rest of its tools.
//!
//! The rules are [`chrome_tooltip`](super::chrome_tooltip)'s: a dwell before
//! the first one, no second wait from one button to the next, and none while
//! a menu is open. A press ends it too, so the tooltip does not cover the
//! canvas the tool was picked for.

use std::borrow::Cow;

use de_editor_core::command_palette::PaletteCommand;
use de_editor_core::editor_ui_state::EditorUiState;
use de_editor_core::{EditorState, Tool, ToolbarHover};

use crate::widgets::chrome_tooltip::{ChromeTooltip, TOOLTIP_DWELL_MS};
use crate::widgets::editor_state_ext::{theme_for, translate};
use crate::widgets::host_canvas_geometry::toolbar_rect_for;
use crate::widgets::toolbar::{Toolbar, ToolbarAction, ToolbarItem};
use crate::widgets::tooltip::{self, TooltipPlacement};
use crate::widgets::PaintCx;
use crate::Rect;

/// Both spellings open the palette; see `keyboard_palette` in the desktop.
const PALETTE_CHORD: &str = if cfg!(any(target_os = "windows", target_os = "linux")) {
    "Ctrl+K"
} else {
    "\u{2318}K"
};

fn due_ms(ui: &EditorUiState) -> Option<u64> {
    ui.toolbar_hover?;
    if ui.shape_picker.open {
        return None;
    }
    Some(ui.toolbar_hover_since_ms?.saturating_add(TOOLTIP_DWELL_MS))
}

/// The rail item whose tooltip should be on screen at `now_ms`.
pub fn visible_item(ui: &EditorUiState, now_ms: u64) -> Option<ToolbarHover> {
    (now_ms >= due_ms(ui)?).then_some(ui.toolbar_hover?)
}

/// When a pending tooltip becomes due, for the hosts' animation scheduler.
pub fn next_deadline_ms(ui: &EditorUiState, now_ms: u64) -> Option<u64> {
    due_ms(ui).filter(|due| now_ms < *due)
}

/// The command that picks `tool`: it already has the tool's name and key.
fn command_for(tool: Tool) -> Option<PaletteCommand> {
    use PaletteCommand as C;
    Some(match tool {
        Tool::Select => C::ToolSelect,
        Tool::Frame => C::ToolFrame,
        Tool::Rect => C::ToolRectangle,
        Tool::Ellipse => C::ToolEllipse,
        Tool::Polygon => C::ToolPolygon,
        Tool::Star => C::ToolStar,
        Tool::Line => C::ToolLine,
        Tool::Browser => C::ToolBrowser,
        Tool::Pen => C::ToolPen,
        Tool::Pencil => C::ToolPencil,
        Tool::Text => C::ToolText,
        Tool::Note => C::ToolNote,
        Tool::Hand => C::ToolHand,
        _ => return None,
    })
}

/// What `item`'s tooltip says.
pub fn tooltip_for(state: &EditorState, item: ToolbarItem) -> Option<ChromeTooltip> {
    let ui = &state.editor_ui;
    let command = |command: PaletteCommand| {
        let chord = command.chord();
        (
            translate(ui, command.spec().label_key),
            (!chord.is_empty()).then_some(chord),
        )
    };
    let (name, shortcut) = match item {
        ToolbarItem::Tool(tool, _) => command(command_for(tool)?),
        ToolbarItem::Slot(slot) => {
            let (name, shortcut) = command(command_for(ui.tool_slots.tool(slot))?);
            return Some(ChromeTooltip {
                label: format!("{name} \u{b7} {}", translate(ui, "tooltip.rail.moreTools")).into(),
                shortcut,
            });
        }
        ToolbarItem::Action(ToolbarAction::ImportImage, _) => command(PaletteCommand::InsertImage),
        ToolbarItem::Action(ToolbarAction::OpenCommandPalette, _) => {
            (translate(ui, "tooltip.rail.commands"), Some(PALETTE_CHORD))
        }
        ToolbarItem::Action(..) | ToolbarItem::PanelToggle | ToolbarItem::Divider => return None,
    };
    Some(ChromeTooltip {
        label: Cow::Borrowed(name),
        shortcut,
    })
}

/// Paint the due tooltip beside its button. Hosts call it in the pass of
/// [`paint_chrome_tooltip`](super::chrome_tooltip::paint_chrome_tooltip).
/// Returns the painted rect, for tests.
pub fn paint_tool_rail_tooltip(
    cx: &mut PaintCx<'_>,
    state: &EditorState,
    viewport_w: f32,
    viewport_h: f32,
    now_ms: u64,
) -> Option<Rect> {
    let ui = &state.editor_ui;
    let hover = visible_item(ui, now_ms)?;
    let rail = toolbar_rect_for(state, viewport_w, viewport_h);
    let (item, anchor) = Toolbar::for_editor(state).hovered_item(rail, hover)?;
    let ChromeTooltip { label, shortcut } = tooltip_for(state, item)?;
    Some(tooltip::paint_tooltip(
        cx,
        &theme_for(ui),
        anchor,
        &label,
        shortcut,
        TooltipPlacement::Right,
        Some(tooltip::viewport_clamp(viewport_w)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rail_button_has_a_name_and_every_slot_mentions_its_menu() {
        let state = EditorState::new();
        for item in Toolbar::for_editor(&state).items {
            let tip = tooltip_for(&state, item);
            match item {
                ToolbarItem::PanelToggle | ToolbarItem::Divider => assert!(tip.is_none()),
                _ => {
                    let tip = tip.unwrap_or_else(|| panic!("no tooltip for {item:?}"));
                    assert!(!tip.label.is_empty() && !tip.label.contains("tooltip."));
                    if matches!(item, ToolbarItem::Slot(_)) {
                        let more = translate(&state.editor_ui, "tooltip.rail.moreTools");
                        assert!(tip.label.ends_with(more));
                    }
                }
            }
        }
    }

    #[test]
    fn a_slot_names_the_tool_it_carries() {
        let mut state = EditorState::new();
        state.editor_ui.tool_slots.carry(Tool::Pencil);
        let item = ToolbarItem::Slot(de_editor_core::ToolSlot::Draw);
        let tip = tooltip_for(&state, item).expect("tooltip");
        assert!(tip.label.starts_with("Pencil"), "{}", tip.label);
        assert_eq!(tip.shortcut, Some(PaletteCommand::ToolPencil.chord()));
    }
}
