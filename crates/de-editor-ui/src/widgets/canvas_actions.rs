//! `CanvasActions` — the floating action pill at the canvas top-right
//! (#30, #402): agents and MCP · `</>` Code view · Preview · Download ·
//! Export.
//!
//! The first button carries a green dot while an agent or an MCP server is
//! live; how many of each is its tooltip. The pill is as wide as the
//! inspector under it where there is room, with Export at its right end.
//!
//! Export is as wide as its label measured in the face it is painted in
//! (#440): layout takes [`LabelWidths`], measuring while painting and
//! reading the kept widths while hit-testing, so the painted and the
//! clickable box are one rect.

use crate::theme::Theme;
use crate::widgets::chrome_hit::ChromeHit;
use crate::widgets::editor_state_ext::{theme_for, translate};
use crate::widgets::home_surface::{draw_glyph, HomeGlyph};
use crate::widgets::icons::Icon;
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::text_metrics::{measure_chrome_weighted, CHROME_FONT_FAMILY};
use crate::widgets::{LayoutBox, LayoutCx, PaintCx, Widget, WidgetId};
use crate::{Color, Point2D, Rect, TextLayout};
use de_editor_core::chrome_metrics::{ChromeMetrics, CHROME_PILL_HEIGHT};
use de_editor_core::editor_ui_state::EditorUiState;
use de_editor_core::ChromeButton;

const RADIUS: f32 = 12.0;
const PAD: f32 = 4.0;
const BUTTON: f32 = 28.0;
const GAP: f32 = 4.0;
const EXPORT_PAD_X: f32 = 14.0;
const EXPORT_RADIUS: f32 = 7.0;
const EXPORT_WEIGHT: u16 = 600;
/// The live mark, in the first button's top-right corner.
const STATUS_DOT: f32 = 6.0;
const STATUS_DOT_INSET: f32 = 4.0;

/// The group's rects, from one layout pass shared by paint and hit-test.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasActionsLayout {
    pub rect: Rect,
    pub status: Rect,
    pub code: Rect,
    pub preview: Rect,
    pub download: Rect,
    pub export: Rect,
}

/// What the first button reports: agents an editor turn can use (verified
/// CLI providers plus ready built-in API agents) and CLIs with MCP on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AgentStatus {
    pub agents: u32,
    pub mcp: u32,
}

impl AgentStatus {
    pub fn for_editor_ui(ui: &EditorUiState) -> Self {
        let settings = &ui.agent_settings;
        let connected = settings
            .verified_connected_mask()
            .iter()
            .filter(|&&c| c)
            .count() as u32;
        let builtin = settings
            .builtin_agents
            .iter()
            .filter(|agent| agent.ready())
            .count() as u32;
        let mcp = settings.mcp_cli_enabled.iter().filter(|&&e| e).count() as u32;
        Self {
            agents: connected + builtin,
            mcp,
        }
    }

    /// Anything live — paints the green dot.
    pub fn live(self) -> bool {
        self.agents > 0 || self.mcp > 0
    }
}

pub struct CanvasActions {
    pub label_export: &'static str,
    pub status: AgentStatus,
    pub theme: Theme,
    /// The right panel is showing generated code.
    pub code_active: bool,
    /// Canvas is in Preview (Play) mode — the Play glyph becomes Stop.
    pub preview_active: bool,
    pub hover: Option<ChromeButton>,
    pub pressed: Option<ChromeButton>,
    metrics: &'static ChromeMetrics,
}

impl CanvasActions {
    pub fn for_editor_ui(ui: &EditorUiState) -> Self {
        let status = AgentStatus::for_editor_ui(ui);
        Self {
            label_export: translate(ui, "export.title"),
            status,
            theme: theme_for(ui),
            code_active: ui.property_tab == de_editor_core::PropertyTab::Code,
            preview_active: ui.preview.mode,
            hover: ui.chrome_button_hover,
            pressed: match ui.pressed_button {
                Some(de_editor_core::ButtonPressTarget::Chrome(button)) => Some(button),
                _ => None,
            },
            metrics: ui.chrome_density.metrics(),
        }
    }

    fn export_width(&self, widths: &mut LabelWidths<'_>) -> f32 {
        widths.chrome_weighted(
            self.label_export,
            self.metrics.pill_label_size,
            EXPORT_WEIGHT,
        ) + EXPORT_PAD_X * 2.0
    }

    /// The pill's width: the inspector's, or (`tight`, or when the content
    /// needs more) just what is in it.
    pub fn width(&self, tight: bool, widths: &mut LabelWidths<'_>) -> f32 {
        let content = PAD * 2.0 + (BUTTON + GAP) * 4.0 + self.export_width(widths);
        if tight {
            content
        } else {
            content.max(self.metrics.inspector_width)
        }
    }

    /// Lay the pill out with its top-right corner at `(right, top)`.
    pub fn layout_right(
        &self,
        right: f32,
        top: f32,
        tight: bool,
        widths: &mut LabelWidths<'_>,
    ) -> CanvasActionsLayout {
        let width = self.width(tight, widths);
        let rect = Rect::xywh(right - width, top, width, CHROME_PILL_HEIGHT);
        let y = top + (CHROME_PILL_HEIGHT - BUTTON) / 2.0;
        let slot = |i: f32| Rect::xywh(rect.origin.x + PAD + i * (BUTTON + GAP), y, BUTTON, BUTTON);
        let export_w = self.export_width(widths);
        CanvasActionsLayout {
            rect,
            status: slot(0.0),
            code: slot(1.0),
            preview: slot(2.0),
            download: slot(3.0),
            export: Rect::xywh(right - PAD - export_w, y, export_w, BUTTON),
        }
    }

    pub fn hit_test(&self, layout: &CanvasActionsLayout, point: Point2D) -> Option<ChromeHit> {
        if !layout.rect.contains(point) {
            return None;
        }
        [
            (layout.status, ChromeHit::OpenAgentSettings),
            (layout.code, ChromeHit::ToggleCodeView),
            (layout.preview, ChromeHit::TogglePreview),
            (layout.download, ChromeHit::OpenExportMenu),
            (layout.export, ChromeHit::OpenExportDialog),
        ]
        .into_iter()
        .find_map(|(rect, hit)| rect.contains(point).then_some(hit))
    }

    /// The rect a chrome button's tooltip / dropdown anchors to.
    pub fn button_rect(&self, layout: &CanvasActionsLayout, button: ChromeButton) -> Option<Rect> {
        match button {
            ChromeButton::ToggleCodeView => Some(layout.code),
            ChromeButton::TogglePreview => Some(layout.preview),
            ChromeButton::OpenExportMenu => Some(layout.download),
            ChromeButton::OpenExportDialog => Some(layout.export),
            ChromeButton::OpenAgentSettings => Some(layout.status),
            _ => None,
        }
    }

    fn paint_icon_button(
        &self,
        cx: &mut PaintCx<'_>,
        rect: Rect,
        icon: HomeGlyph,
        button: ChromeButton,
        active: bool,
    ) {
        let hovered = self.hover == Some(button);
        let pressed = self.pressed == Some(button);
        if hovered || pressed || active {
            cx.backend
                .fill_round_rect(rect, 7.0, self.theme.button_hover);
        }
        let color = if active {
            self.theme.primary
        } else if hovered || pressed {
            self.theme.foreground
        } else {
            self.theme.muted_foreground
        };
        let size = self.metrics.tool_icon_size;
        draw_glyph(
            cx.backend,
            icon,
            Point2D::new(
                rect.origin.x + (BUTTON - size) / 2.0,
                rect.origin.y + (BUTTON - size) / 2.0,
            ),
            size,
            color,
            1.5,
        );
    }

    pub fn paint_layout(&self, cx: &mut PaintCx<'_>, layout: &CanvasActionsLayout) {
        let theme = self.theme;
        cx.backend.fill_round_rect(layout.rect, RADIUS, theme.card);
        cx.backend
            .stroke_round_rect(layout.rect, RADIUS, theme.border, 1.0);
        self.paint_icon_button(
            cx,
            layout.status,
            HomeGlyph::Plug,
            ChromeButton::OpenAgentSettings,
            false,
        );
        if self.status.live() {
            cx.backend.fill_oval(
                Rect::xywh(
                    layout.status.origin.x + BUTTON - STATUS_DOT_INSET - STATUS_DOT,
                    layout.status.origin.y + STATUS_DOT_INSET,
                    STATUS_DOT,
                    STATUS_DOT,
                ),
                theme.status_success,
            );
        }
        self.paint_icon_button(
            cx,
            layout.code,
            HomeGlyph::Shared(Icon::Code),
            ChromeButton::ToggleCodeView,
            self.code_active,
        );
        let preview_icon = if self.preview_active {
            Icon::Square
        } else {
            Icon::Play
        };
        self.paint_icon_button(
            cx,
            layout.preview,
            HomeGlyph::Shared(preview_icon),
            ChromeButton::TogglePreview,
            self.preview_active,
        );
        self.paint_icon_button(
            cx,
            layout.download,
            HomeGlyph::Shared(Icon::Download),
            ChromeButton::OpenExportMenu,
            false,
        );

        let lifted = self.hover == Some(ChromeButton::OpenExportDialog)
            || self.pressed == Some(ChromeButton::OpenExportDialog);
        let fill = if lifted {
            Color {
                a: theme.primary.a * 0.88,
                ..theme.primary
            }
        } else {
            theme.primary
        };
        cx.backend
            .fill_round_rect(layout.export, EXPORT_RADIUS, fill);
        let size = self.metrics.pill_label_size;
        let label_w = measure_chrome_weighted(cx.backend, self.label_export, size, EXPORT_WEIGHT);
        let x = layout.export.origin.x + (layout.export.size.x - label_w) / 2.0;
        let run = TextLayout::single_run(
            self.label_export,
            CHROME_FONT_FAMILY,
            size,
            theme.primary_foreground.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(EXPORT_WEIGHT);
        cx.backend.draw_text(
            &run,
            Point2D::new(
                x,
                jian_widgets::centered_text_baseline_y(layout.export, size),
            ),
        );
    }
}

/// `"{N} agent[s] · {M} MCP"`, each half only when non-zero; the set-up
/// label ("Agents & MCP", or "MCP" inside a VS Code embed) when neither is.
pub fn status_text(ui: &EditorUiState, status: AgentStatus) -> String {
    if !status.live() {
        return if ui.embed == de_editor_core::EmbedHost::VsCode {
            translate(ui, "topbar.mcp")
        } else {
            translate(ui, "topbar.agentsAndMcp")
        }
        .to_string();
    }
    let mut parts = Vec::with_capacity(2);
    if status.agents > 0 {
        let word = if status.agents == 1 {
            translate(ui, "topbar.agentSingular")
        } else {
            translate(ui, "topbar.agentPlural")
        };
        parts.push(format!("{} {word}", status.agents));
    }
    if status.mcp > 0 {
        parts.push(format!("{} MCP", status.mcp));
    }
    parts.join(" · ")
}

impl Widget for CanvasActions {
    fn id(&self) -> WidgetId {
        WidgetId::new(5001)
    }

    fn layout(&self, _cx: &LayoutCx) -> LayoutBox {
        LayoutBox {
            rect: Rect {
                origin: Point2D::ZERO,
                size: Point2D::new(
                    self.width(false, &mut LabelWidths::cached()),
                    CHROME_PILL_HEIGHT,
                ),
            },
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        let layout = self.layout_right(
            rect.origin.x + rect.size.x,
            rect.origin.y,
            false,
            &mut LabelWidths::measuring(&mut *cx.backend),
        );
        self.paint_layout(cx, &layout);
    }

    fn access_node(&self) -> accesskit::Node {
        let mut node = accesskit::Node::new(accesskit::Role::Toolbar);
        node.set_label("Canvas actions");
        node
    }
}

#[cfg(test)]
#[path = "canvas_actions_tests.rs"]
mod canvas_actions_tests;
