//! `ShapePicker` — the menu of a rail slot (#30, #402): the shapes
//! (Rectangle, Ellipse, Polygon, Star, Line, the icon picker, Browser), or
//! Pen and Pencil.
//!
//! Anchored to the right of the slot `editor_ui.tool_slots.menu` names
//! while `EditorUiState::shape_picker.open`. Picking a tool makes the slot
//! carry it, sets the active tool, and closes the menu; `Icon` opens the
//! icon picker.

use crate::theme::Theme;
use crate::widgets::button::paint_button_feedback_wash;
use crate::widgets::editor_state_ext::{theme_for, translate};
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::toolbar::icon_for_tool;
use crate::widgets::{LayoutBox, LayoutCx, PaintCx, Widget, WidgetId};
use crate::{Point2D, Rect, TextLayout};
use de_editor_core::editor_ui_state::EditorUiState;
use de_editor_core::{chrome_metrics::ChromeMetrics, Tool, ToolSlot};
pub use jian_widgets::components::select::SelectHit;
use jian_widgets::components::select::SelectState;

pub const SHAPE_PICKER_WIDTH: f32 = 200.0;
const ROW_PAD_X: f32 = 12.0;
/// Top + bottom padding inside the panel, so the first / last rows don't sit
/// flush against the rounded panel edge. Hit-testing accounts for it (see
/// `hit_popup`), so paint + hit stay aligned.
const PANEL_PAD_Y: f32 = 6.0;
/// Vertical inset of the selected / hover highlight within its row slot, so the
/// wash has a little breathing room top + bottom within each (taller) row.
const ROW_HL_INSET_Y: f32 = 1.0;

/// What the user picked from the dropdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeChoice {
    /// Pick one of the slot's tools.
    Tool(Tool),
    /// Open the icon picker (host concern; this widget only
    /// reports the intent).
    OpenIconPicker,
    /// Open a file dialog to import an image / SVG (no menu row since the
    /// rail's Image button took it over; kept for the shared press flow).
    ImportImageOrSvg,
}

struct PickerRow {
    icon: Icon,
    label: &'static str,
    choice: ShapeChoice,
}

pub struct ShapePicker {
    pub id: WidgetId,
    pub theme: Theme,
    /// The tool the slot carries.
    pub current: Tool,
    pub slot: ToolSlot,
    metrics: &'static ChromeMetrics,
    pub state: SelectState,
    rows: Vec<PickerRow>,
}

impl ShapePicker {
    pub fn for_editor_ui(ui: &EditorUiState) -> Self {
        let slot = ui.tool_slots.menu;
        let tool = |tool: Tool, key: &'static str| PickerRow {
            icon: icon_for_tool(tool),
            label: translate(ui, key),
            choice: ShapeChoice::Tool(tool),
        };
        let rows = match slot {
            ToolSlot::Shapes => vec![
                tool(Tool::Rect, "shapes.rectangle"),
                tool(Tool::Ellipse, "shapes.ellipse"),
                tool(Tool::Polygon, "shapes.polygon"),
                tool(Tool::Star, "shapes.star"),
                tool(Tool::Line, "shapes.line"),
                PickerRow {
                    icon: Icon::Sparkles,
                    label: translate(ui, "shapes.icon"),
                    choice: ShapeChoice::OpenIconPicker,
                },
                tool(Tool::Browser, "shapes.browser"),
            ],
            ToolSlot::Draw => vec![
                tool(Tool::Pen, "shapes.pen"),
                tool(Tool::Pencil, "shapes.pencil"),
            ],
        };
        Self {
            id: WidgetId::new(5200),
            theme: theme_for(ui),
            current: ui.tool_slots.tool(slot),
            slot,
            metrics: ui.chrome_density.metrics(),
            state: ui.shape_picker.clone(),
            rows,
        }
    }

    fn row_height(&self) -> f32 {
        self.metrics.tool_menu_row_height
    }

    /// Total panel height: top + bottom padding plus the row slots.
    pub fn panel_height(&self) -> f32 {
        PANEL_PAD_Y * 2.0 + self.row_height() * self.rows.len() as f32
    }

    /// Map a point to a row, accounting for the panel's top/bottom padding so
    /// hit-testing stays aligned with `paint`. Own math (not `Select::hit`)
    /// because the shared Select has no padding concept.
    pub fn hit_popup(&self, panel_rect: Rect, point: Point2D) -> SelectHit {
        if !panel_rect.contains(point) {
            return SelectHit::Outside;
        }
        let local_y = point.y - panel_rect.origin.y - PANEL_PAD_Y;
        if local_y < 0.0 {
            return SelectHit::Inside; // top padding
        }
        let idx = (local_y / self.row_height()) as usize;
        if idx < self.rows.len() {
            SelectHit::Row(idx)
        } else {
            SelectHit::Inside // bottom padding
        }
    }

    pub fn choice_at(&self, idx: usize) -> Option<ShapeChoice> {
        self.rows.get(idx).map(|r| r.choice)
    }

    /// Hit-test the panel — returns the choice on the row under
    /// `point`, or `None` if the cursor is in the chrome / outside.
    pub fn hit_test(&self, panel_rect: Rect, point: Point2D) -> Option<ShapeChoice> {
        match self.hit_popup(panel_rect, point) {
            SelectHit::Row(idx) => self.choice_at(idx),
            SelectHit::Inside | SelectHit::Outside => None,
        }
    }
}

impl Widget for ShapePicker {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn layout(&self, _cx: &LayoutCx) -> LayoutBox {
        LayoutBox {
            rect: Rect {
                origin: Point2D::new(0.0, 0.0),
                size: Point2D::new(SHAPE_PICKER_WIDTH, self.panel_height()),
            },
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        cx.backend.fill_round_rect(rect, 8.0, self.theme.popover);
        cx.backend
            .stroke_round_rect(rect, 8.0, self.theme.border, 1.0);

        let (row_h, icon_size) = (self.row_height(), self.metrics.tool_icon_size);
        for (idx, row) in self.rows.iter().enumerate() {
            let row_y = rect.origin.y + PANEL_PAD_Y + idx as f32 * row_h;
            // Highlight rect only — inset vertically for top/bottom breathing
            // room. Icon + label below use `row_y` (the slot top), so they stay
            // centered in the whole slot.
            let row_rect = Rect {
                origin: Point2D::new(rect.origin.x + 4.0, row_y + ROW_HL_INSET_Y),
                size: Point2D::new(rect.size.x - 8.0, row_h - 2.0 * ROW_HL_INSET_Y),
            };
            let active = matches!(row.choice, ShapeChoice::Tool(t) if t == self.current);
            let hovered = !active && self.state.hover == Some(idx);
            let pressed = !active && self.state.pressed == Some(idx);
            if active {
                cx.backend
                    .fill_round_rect(row_rect, 6.0, self.theme.row_selected_primary);
            } else if hovered || pressed {
                paint_button_feedback_wash(
                    cx.backend,
                    &self.theme,
                    row_rect,
                    6.0,
                    hovered,
                    pressed,
                );
            }
            let icon_color = if active {
                self.theme.primary
            } else {
                self.theme.foreground
            };
            draw_icon(
                cx.backend,
                row.icon,
                Point2D::new(
                    row_rect.origin.x + ROW_PAD_X,
                    row_y + (row_h - icon_size) / 2.0,
                ),
                icon_size,
                icon_color,
                1.4,
            );
            let label = TextLayout::single_run(
                row.label,
                crate::widgets::text_metrics::CHROME_FONT_FAMILY,
                13.0,
                (if active {
                    self.theme.primary
                } else {
                    self.theme.foreground
                })
                .to_jian(),
                Point2D::new(0.0, 0.0),
            );
            cx.backend.draw_text(
                &label,
                Point2D::new(
                    row_rect.origin.x + ROW_PAD_X + icon_size + 12.0,
                    // Baseline centered in the row slot (13px label).
                    row_y + row_h / 2.0 + 4.5,
                ),
            );
        }
    }

    fn access_node(&self) -> accesskit::Node {
        let mut node = accesskit::Node::new(accesskit::Role::Menu);
        node.set_label("Shape tools");
        node
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, RenderBackend};

    #[derive(Default)]
    struct RoundFillBackend {
        fills: Vec<(Rect, f32, Color)>,
    }

    impl RenderBackend for RoundFillBackend {
        fn begin_frame(&mut self) {}
        fn end_frame(&mut self) {}
        fn fill_rect(&mut self, _: Rect, _: Color) {}
        fn stroke_rect(&mut self, _: Rect, _: Color, _: f32) {}
        fn draw_text(&mut self, _: &TextLayout, _: Point2D) {}
        fn clip_rect(&mut self, _: Rect) {}
        fn stroke_line(&mut self, _: Point2D, _: Point2D, _: Color, _: f32) {}
        fn fill_round_rect(&mut self, rect: Rect, radius: f32, color: Color) {
            self.fills.push((rect, radius, color));
        }
        fn stroke_round_rect(&mut self, _: Rect, _: f32, _: Color, _: f32) {}
        fn stroke_svg_path(&mut self, _: &str, _: Point2D, _: f32, _: Color, _: f32) {}
        fn save(&mut self) {}
        fn restore(&mut self) {}
        fn translate(&mut self, _: Point2D) {}
        fn resize(&mut self, _: u32, _: u32) {}
        fn dpi_scale(&self) -> f32 {
            1.0
        }
    }

    fn color_close(a: Color, b: Color) -> bool {
        (a.r - b.r).abs() < 1e-6
            && (a.g - b.g).abs() < 1e-6
            && (a.b - b.b).abs() < 1e-6
            && (a.a - b.a).abs() < 1e-6
    }

    #[test]
    fn hit_select_uses_shared_outside_protocol() {
        let mut ui = de_editor_core::editor_ui_state::EditorUiState::new();
        ui.shape_picker.open = true;
        let picker = ShapePicker::for_editor_ui(&ui);
        let panel_rect = Rect {
            origin: Point2D::new(100.0, 50.0),
            size: Point2D::new(SHAPE_PICKER_WIDTH, picker.panel_height()),
        };

        assert_eq!(
            picker.hit_popup(panel_rect, Point2D::new(150.0, 50.0 + 10.0)),
            SelectHit::Row(0)
        );
        assert_eq!(
            picker.hit_popup(panel_rect, Point2D::new(99.0, 50.0)),
            SelectHit::Outside
        );
    }

    #[test]
    fn first_row_resolves_to_rectangle() {
        let mut ui = de_editor_core::editor_ui_state::EditorUiState::new();
        ui.shape_picker.open = true;
        let picker = ShapePicker::for_editor_ui(&ui);
        let panel_rect = Rect {
            origin: Point2D::new(100.0, 50.0),
            size: Point2D::new(SHAPE_PICKER_WIDTH, picker.panel_height()),
        };
        let hit = picker.hit_test(panel_rect, Point2D::new(150.0, 50.0 + 10.0));
        assert_eq!(hit, Some(ShapeChoice::Tool(Tool::Rect)));
    }

    #[test]
    fn the_row_after_polygon_picks_the_star_tool() {
        let mut ui = de_editor_core::editor_ui_state::EditorUiState::new();
        ui.shape_picker.open = true;
        let picker = ShapePicker::for_editor_ui(&ui);
        let panel_rect = Rect {
            origin: Point2D::new(0.0, 0.0),
            size: Point2D::new(SHAPE_PICKER_WIDTH, picker.panel_height()),
        };
        let star_y = PANEL_PAD_Y + 3.5 * picker.row_height();
        let hit = picker.hit_test(panel_rect, Point2D::new(50.0, star_y));
        assert_eq!(hit, Some(ShapeChoice::Tool(Tool::Star)));
    }

    #[test]
    fn the_icon_row_opens_the_icon_picker_and_the_last_picks_the_browser() {
        let mut ui = de_editor_core::editor_ui_state::EditorUiState::new();
        ui.shape_picker.open = true;
        let picker = ShapePicker::for_editor_ui(&ui);
        let panel_rect = Rect {
            origin: Point2D::new(0.0, 0.0),
            size: Point2D::new(SHAPE_PICKER_WIDTH, picker.panel_height()),
        };
        let icon_y = PANEL_PAD_Y + 5.5 * picker.row_height();
        let hit = picker.hit_test(panel_rect, Point2D::new(50.0, icon_y));
        assert_eq!(hit, Some(ShapeChoice::OpenIconPicker));
        let last_y = PANEL_PAD_Y + 6.5 * picker.row_height();
        let hit = picker.hit_test(panel_rect, Point2D::new(50.0, last_y));
        assert_eq!(hit, Some(ShapeChoice::Tool(Tool::Browser)));
    }

    #[test]
    fn pressed_row_uses_shared_select_feedback() {
        let mut ui = de_editor_core::editor_ui_state::EditorUiState::new();
        ui.shape_picker.open = true;
        ui.shape_picker.pressed = Some(1);
        let picker = ShapePicker::for_editor_ui(&ui);
        let panel_rect = Rect {
            origin: Point2D::new(100.0, 50.0),
            size: Point2D::new(SHAPE_PICKER_WIDTH, picker.panel_height()),
        };
        // Row index 1's highlight wash mirrors paint(): slot top at
        // PANEL_PAD_Y + idx*picker.row_height(), then inset vertically by ROW_HL_INSET_Y.
        let row_y = panel_rect.origin.y + PANEL_PAD_Y + picker.row_height();
        let pressed_row = Rect {
            origin: Point2D::new(panel_rect.origin.x + 4.0, row_y + ROW_HL_INSET_Y),
            size: Point2D::new(
                panel_rect.size.x - 8.0,
                picker.row_height() - 2.0 * ROW_HL_INSET_Y,
            ),
        };
        let expected = picker
            .theme
            .button_hover
            .with_alpha(picker.theme.button_hover.a * 1.8);
        let mut backend = RoundFillBackend::default();
        let mut cx = PaintCx {
            backend: &mut backend,
        };

        picker.paint(&mut cx, panel_rect);

        assert!(
            backend.fills.iter().any(|(fill, radius, color)| {
                *fill == pressed_row
                    && (*radius - 6.0).abs() < 0.01
                    && color_close(*color, expected)
            }),
            "pressed shape picker row should paint the shared pressed feedback token"
        );
    }
}
