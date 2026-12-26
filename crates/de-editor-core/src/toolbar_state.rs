//! State-layer mirrors of the vertical toolbar's hit + action enums.
//!
//! Lives in its own module (not `editor_ui_state.rs`) because that
//! file already sits over the 800-line repo cap — every new field
//! that lands on `EditorUiState` should bring its supporting types
//! here so the spine stops growing.
//!
//! `ToolbarAction` mirrors `de_editor_ui::widgets::toolbar::ToolbarAction`
//! and `ToolbarHover` mirrors `ToolbarHit`. Both stay free of widget
//! dependencies so `de-editor-core` remains wasm32-clean.

use crate::tool::Tool;

/// One-shot action a toolbar button can dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarAction {
    Undo,
    Redo,
    ToggleVariablesPanel,
    ToggleDesignPanel,
    /// Import an image or SVG file onto the canvas.
    ImportImage,
    /// The rail's last button.
    OpenCommandPalette,
}

/// A rail button that stands for several tools: it carries the last one
/// used and lists the rest in a menu (#402).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolSlot {
    /// Rectangle, Ellipse, Polygon, Star, Line, Browser (and the icon picker).
    #[default]
    Shapes,
    /// Pen, Pencil.
    Draw,
}

impl ToolSlot {
    /// The slot that holds `tool`, if one does.
    pub fn of(tool: Tool) -> Option<Self> {
        match tool {
            Tool::Rect
            | Tool::Ellipse
            | Tool::Polygon
            | Tool::Star
            | Tool::Line
            | Tool::Browser => Some(Self::Shapes),
            Tool::Pen | Tool::Pencil => Some(Self::Draw),
            _ => None,
        }
    }
}

/// The tool each slot carries, and whose menu `shape_picker` shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolSlots {
    pub shape: Tool,
    pub draw: Tool,
    pub menu: ToolSlot,
}

impl Default for ToolSlots {
    fn default() -> Self {
        Self {
            shape: Tool::Rect,
            draw: Tool::Pen,
            menu: ToolSlot::Shapes,
        }
    }
}

impl ToolSlots {
    pub fn tool(&self, slot: ToolSlot) -> Tool {
        match slot {
            ToolSlot::Shapes => self.shape,
            ToolSlot::Draw => self.draw,
        }
    }

    /// `tool` was picked, from anywhere: its slot shows it from now on.
    pub fn carry(&mut self, tool: Tool) {
        match ToolSlot::of(tool) {
            Some(ToolSlot::Shapes) => self.shape = tool,
            Some(ToolSlot::Draw) => self.draw = tool,
            None => {}
        }
    }
}

/// Which toolbar item the cursor is over. `None` on
/// `EditorUiState.toolbar_hover` = no hover wash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarHover {
    Tool(Tool),
    Action(ToolbarAction),
    /// A slot whose menu the press opens.
    Slot(ToolSlot),
}
