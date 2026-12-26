//! `Toolbar` — the floating tool rail at the canvas's left edge (#30, #402).
//!
//! Top to bottom: the left panel's toggle while the panel is shut, then
//! Select, Frame, Shapes, Pen, Text, Image, Note, Hand, and Commands.
//! Shapes and Pen are slots: each carries the last of its tools used, and
//! its menu (a right press, or a press on the slot that is on already)
//! lists the others. Image is a one-shot action.
//!
//! The toggle is the floating chrome's button (`panel_toggle`); the rail
//! only keeps its place, and gives it up while the panel slides open.

use crate::theme::Theme;
use crate::widgets::editor_state_ext::theme_for;
use crate::widgets::home_surface::{glyph_paths, HomeGlyph};
use crate::widgets::icons::Icon;
use crate::widgets::{LayoutBox, LayoutCx, PaintCx, Widget, WidgetId};
use crate::{Point2D, Rect};
use de_editor_core::chrome_metrics::ChromeMetrics;
use de_editor_core::{EditorState, Tool, ToolSlot, ToolSlots};

const STROKE_W: f32 = 1.5;
/// Between two neighbours on the rail.
const GAP: f32 = 2.0;
/// A hairline between two groups, with 1 px of air on both sides.
const DIVIDER_BAND: f32 = 3.0;
/// From the rail's button column to the ends of a hairline.
const DIVIDER_INSET: f32 = 5.0;
const RADIUS: f32 = 12.0;
/// The mark in a slot's corner that says there is more behind it.
const TICK: f32 = 4.0;
const TICK_INSET: f32 = 4.0;

/// One place on the rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarItem {
    /// Where the left panel's toggle sits while the panel is shut.
    PanelToggle,
    Tool(Tool, Icon),
    Action(ToolbarAction, HomeGlyph),
    Slot(ToolSlot),
    Divider,
}

/// One-shot action a toolbar button (or its File-menu twin) dispatches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarAction {
    Undo,
    Redo,
    ToggleVariablesPanel,
    ToggleDesignPanel,
    /// Import an image or SVG file onto the canvas.
    ImportImage,
    OpenCommandPalette,
}

/// Hit-test result for a press inside the rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarHit {
    Tool(Tool),
    Action(ToolbarAction),
    /// Open or close a slot's menu.
    ToggleMenu(ToolSlot),
}

pub struct Toolbar {
    pub id: WidgetId,
    pub items: Vec<ToolbarItem>,
    pub active: Tool,
    pub theme: Theme,
    pub slots: ToolSlots,
    /// Which item the cursor is over — drives the per-button hover wash.
    pub hover: Option<de_editor_core::ToolbarHover>,
    pub pressed: Option<de_editor_core::ToolbarHover>,
    /// How much of the panel toggle's place is left: 1 while the panel is
    /// shut, 0 once it is open, between the two while it slides.
    toggle_share: f32,
    metrics: &'static ChromeMetrics,
}

impl Toolbar {
    /// The rail bound to a fresh editor state.
    pub fn default_set() -> Self {
        Self::for_editor(&EditorState::new())
    }

    /// Build the rail bound to the editor's active tool + theme.
    pub fn for_editor(state: &EditorState) -> Self {
        // Form-widget tools are intentionally NOT on the rail: widget
        // nodes are authored via the component kit (uikit) / AI+MCP and
        // matched by the jian runtime, not dropped as primitive tools.
        let items = vec![
            ToolbarItem::PanelToggle,
            ToolbarItem::Divider,
            ToolbarItem::Tool(Tool::Select, Icon::Cursor),
            ToolbarItem::Tool(Tool::Frame, Icon::Frame),
            ToolbarItem::Slot(ToolSlot::Shapes),
            ToolbarItem::Slot(ToolSlot::Draw),
            ToolbarItem::Tool(Tool::Text, Icon::Type),
            ToolbarItem::Action(ToolbarAction::ImportImage, HomeGlyph::Shared(Icon::Image)),
            ToolbarItem::Tool(Tool::Note, Icon::StickyNote),
            ToolbarItem::Tool(Tool::Hand, Icon::Hand),
            ToolbarItem::Divider,
            ToolbarItem::Action(ToolbarAction::OpenCommandPalette, HomeGlyph::Command),
        ];
        Self {
            id: WidgetId::new(3000),
            items,
            active: state.tool,
            theme: theme_for(&state.editor_ui),
            slots: state.editor_ui.tool_slots,
            hover: state.editor_ui.toolbar_hover,
            pressed: match state.editor_ui.pressed_button {
                Some(de_editor_core::ButtonPressTarget::Toolbar(button)) => Some(button),
                _ => None,
            },
            toggle_share: 1.0 - state.editor_ui.panel_reveal(),
            metrics: state.editor_ui.chrome_density.metrics(),
        }
    }

    fn item_tool(&self, item: &ToolbarItem) -> Option<Tool> {
        match item {
            ToolbarItem::Tool(tool, _) => Some(*tool),
            ToolbarItem::Slot(slot) => Some(self.slots.tool(*slot)),
            _ => None,
        }
    }

    fn item_active(&self, item: &ToolbarItem) -> bool {
        match item {
            ToolbarItem::Tool(tool, _) => *tool == self.active,
            ToolbarItem::Slot(slot) => ToolSlot::of(self.active) == Some(*slot),
            _ => false,
        }
    }

    /// Whether `state` (hover or pressed) names `item`. An active item
    /// never reads as hovered — the active fill already says it.
    fn item_matches(
        &self,
        item: &ToolbarItem,
        state: Option<de_editor_core::ToolbarHover>,
    ) -> bool {
        use crate::widgets::editor_state_ext::toolbar_action;
        use de_editor_core::ToolbarHover as H;
        let Some(state) = state else {
            return false;
        };
        if self.item_active(item) {
            return false;
        }
        match (item, state) {
            (ToolbarItem::Action(action, _), H::Action(a)) => a == toolbar_action(*action),
            (ToolbarItem::Slot(slot), H::Slot(s)) => *slot == s,
            (_, H::Tool(t)) => self.item_tool(item) == Some(t),
            _ => false,
        }
    }

    /// Every item with its rect inside `rail`. A rail shorter than its
    /// [`size`](Self::size) takes the difference from its buttons' heights.
    fn item_rects(&self, rail: Rect) -> impl Iterator<Item = (&ToolbarItem, Rect)> {
        let natural = self.metrics.tool_button_size;
        let short = (self.height(natural) - rail.size.y).max(0.0);
        self.rects_with(rail.origin, natural - short / self.button_count())
    }

    /// The buttons that can get lower. The panel toggle is drawn by the
    /// floating chrome at its own size and keeps its place.
    fn button_count(&self) -> f32 {
        let buttons = self
            .items
            .iter()
            .filter(|item| !matches!(item, ToolbarItem::Divider | ToolbarItem::PanelToggle));
        buttons.count().max(1) as f32
    }

    fn height(&self, button: f32) -> f32 {
        let last = self.rects_with(Point2D::ZERO, button).last();
        last.map_or(0.0, |(_, last)| last.origin.y + last.size.y) + self.metrics.tool_rail_pad
    }

    fn rects_with(
        &self,
        origin: Point2D,
        button: f32,
    ) -> impl Iterator<Item = (&ToolbarItem, Rect)> {
        let width = self.metrics.tool_button_size;
        let pad = self.metrics.tool_rail_pad;
        let mut y = origin.y + pad;
        // While the panel slides, the toggle is already in its tab row; only
        // the room it leaves on the rail closes with the motion.
        let toggle_gone = self.toggle_share < 1.0;
        if toggle_gone {
            y += (width + DIVIDER_BAND + GAP * 2.0) * self.toggle_share;
        }
        let skip = if toggle_gone { 2 } else { 0 };
        self.items.iter().skip(skip).map(move |item| {
            let height = match item {
                ToolbarItem::Divider => DIVIDER_BAND,
                ToolbarItem::PanelToggle => width,
                _ => button,
            };
            let rect = Rect::xywh(origin.x + pad, y, width, height);
            y += height + GAP;
            (item, rect)
        })
    }

    /// The rail's size at the editor's density.
    pub fn size(&self) -> Point2D {
        Point2D::new(
            self.metrics.tool_rail_width(),
            self.height(self.metrics.tool_button_size),
        )
    }

    /// On-screen rect of `slot` — its menu's anchor.
    pub fn slot_rect(&self, rail: Rect, slot: ToolSlot) -> Option<Rect> {
        self.item_rects(rail)
            .find(|(item, _)| **item == ToolbarItem::Slot(slot))
            .map(|(_, r)| r)
    }

    /// The item `hover` names, with its on-screen rect.
    pub fn hovered_item(
        &self,
        rail: Rect,
        hover: de_editor_core::ToolbarHover,
    ) -> Option<(ToolbarItem, Rect)> {
        use de_editor_core::ToolbarHover as H;
        self.item_rects(rail)
            .find(|(item, _)| match (item, hover) {
                (ToolbarItem::Action(action, _), H::Action(a)) => {
                    a == crate::widgets::editor_state_ext::toolbar_action(*action)
                }
                (ToolbarItem::Slot(slot), H::Slot(s)) => *slot == s,
                (_, H::Tool(t)) => self.item_tool(item) == Some(t),
                _ => false,
            })
            .map(|(item, rect)| (*item, rect))
    }

    /// Resolve a left press at `point` to a tool / action. `None` for a
    /// press outside any button (the rail's padding and gaps).
    pub fn hit_test(&self, rect: Rect, point: Point2D) -> Option<ToolbarHit> {
        if !rect.contains(point) {
            return None;
        }
        let (item, _) = self.item_rects(rect).find(|(_, r)| r.contains(point))?;
        match item {
            ToolbarItem::Tool(tool, _) => Some(ToolbarHit::Tool(*tool)),
            // The slot is on already: what a press can still ask for is
            // another of its tools.
            ToolbarItem::Slot(slot) if self.item_active(item) => {
                Some(ToolbarHit::ToggleMenu(*slot))
            }
            ToolbarItem::Slot(slot) => Some(ToolbarHit::Tool(self.slots.tool(*slot))),
            ToolbarItem::Action(action, _) => Some(ToolbarHit::Action(*action)),
            ToolbarItem::PanelToggle | ToolbarItem::Divider => None,
        }
    }

    /// Resolve a right press: a slot opens its menu; every other button has
    /// no secondary action.
    pub fn secondary_hit_test(&self, rect: Rect, point: Point2D) -> Option<ToolbarHit> {
        if !rect.contains(point) {
            return None;
        }
        self.item_rects(rect)
            .find(|(_, r)| r.contains(point))
            .and_then(|(item, _)| match item {
                ToolbarItem::Slot(slot) => Some(ToolbarHit::ToggleMenu(*slot)),
                _ => None,
            })
    }
}

/// The glyph of a tool a slot can carry. Used by the slot and its menu's
/// rows so both stay visually aligned.
pub fn icon_for_tool(tool: Tool) -> Icon {
    match tool {
        Tool::Ellipse => Icon::Circle,
        Tool::Polygon => Icon::Triangle,
        Tool::Star => Icon::Star,
        Tool::Line => Icon::Minus,
        Tool::Browser => Icon::Globe,
        Tool::Pen => Icon::PenTool,
        Tool::Pencil => Icon::Pencil,
        _ => Icon::Square,
    }
}

impl Widget for Toolbar {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn layout(&self, _cx: &LayoutCx) -> LayoutBox {
        LayoutBox {
            rect: Rect {
                origin: Point2D::new(0.0, 0.0),
                size: self.size(),
            },
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        let theme = &self.theme;
        cx.backend.fill_round_rect(rect, RADIUS, theme.card);
        cx.backend
            .stroke_round_rect(rect, RADIUS, theme.border, 1.0);
        for (item, at) in self.item_rects(rect) {
            let paths = match item {
                ToolbarItem::PanelToggle => continue,
                ToolbarItem::Divider => {
                    let line = Rect::xywh(
                        at.origin.x + DIVIDER_INSET,
                        at.origin.y + 1.0,
                        at.size.x - DIVIDER_INSET * 2.0,
                        1.0,
                    );
                    cx.backend.fill_rect(line, theme.border);
                    continue;
                }
                ToolbarItem::Tool(_, icon) => icon.paths(),
                ToolbarItem::Action(_, glyph) => glyph_paths(*glyph),
                ToolbarItem::Slot(slot) => icon_for_tool(self.slots.tool(*slot)).paths(),
            };
            let active = self.item_active(item);
            jian_widgets::components::icon_button::IconButton {
                icon_paths: paths,
                hovered: self.item_matches(item, self.hover),
                pressed: self.item_matches(item, self.pressed),
                active,
                enabled: true,
                icon_size: self.metrics.tool_icon_size,
                stroke_width: STROKE_W,
            }
            .paint(
                cx.backend,
                at,
                &crate::widgets::button::tokens_from_theme(theme),
            );
            if matches!(item, ToolbarItem::Slot(_)) {
                let (right, bottom) = (
                    at.origin.x + at.size.x - TICK_INSET,
                    at.origin.y + at.size.y - TICK_INSET,
                );
                let color = if active {
                    theme.primary_foreground
                } else {
                    theme.muted_subtle
                };
                let corner = [
                    Point2D::new(right, bottom - TICK),
                    Point2D::new(right, bottom),
                    Point2D::new(right - TICK, bottom),
                ];
                cx.backend.fill_polygon(&corner, color);
            }
        }
    }

    fn access_node(&self) -> accesskit::Node {
        let mut node = accesskit::Node::new(accesskit::Role::Toolbar);
        node.set_label("Toolbar");
        node
    }
}

#[cfg(test)]
#[path = "toolbar_tests.rs"]
mod tests;
