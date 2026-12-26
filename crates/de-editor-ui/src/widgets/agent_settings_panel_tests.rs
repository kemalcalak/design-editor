//! Tests for `widgets::agent_settings_panel`: shared fixtures plus the
//! module spine. The bodies live in the sibling `agent_settings_panel_tests/`
//! directory. Controls are found by what a press on them does, never by a
//! copied coordinate, and every page is checked in both densities.

use crate::widgets::agent_settings_panel::{AgentSettingsHit, AgentSettingsPanel};
use crate::widgets::icons::Icon;
use crate::widgets::{PaintCx, Widget};
use crate::{Color, Point2D, Rect, RenderBackend, TextLayout};
use de_editor_core::agent_settings::{
    AgentSettings, AgentSettingsTab, ImageGenField, ImageGenProvider, ImageSearchField,
    ImageTestStatus, SettingsFocus,
};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::{AgentSettingsButton, ButtonPressTarget, EditorState};

mod chrome;
mod feedback;
mod general_tab;
mod images_tab;
mod mcp_tab;

const VIEWPORT: (f32, f32) = (1200.0, 800.0);

/// Records what is painted, where it lands on screen.
#[derive(Default)]
struct CaptureBackend {
    offset: Point2D,
    saved: Vec<Point2D>,
    fills: Vec<(Rect, Color)>,
    round_fills: Vec<(Rect, Color)>,
    round_strokes: Vec<(Rect, Color)>,
    /// Icon path, place and size.
    icons: Vec<(String, Point2D, f32)>,
    texts: Vec<(String, Point2D)>,
}

impl CaptureBackend {
    fn on_screen(&self, rect: Rect) -> Rect {
        Rect {
            origin: self.point(rect.origin),
            size: rect.size,
        }
    }

    fn point(&self, at: Point2D) -> Point2D {
        Point2D::new(at.x + self.offset.x, at.y + self.offset.y)
    }

    fn text_at(&self, text: &str) -> Option<Point2D> {
        let mut texts = self.texts.iter();
        texts.find(|(t, _)| t == text).map(|(_, at)| *at)
    }

    /// The carets painted in `color`.
    fn carets(&self, color: Color) -> Vec<Rect> {
        self.fills
            .iter()
            .filter(|(rect, fill)| *fill == color && (rect.size.x - 1.5).abs() < 0.01)
            .map(|(rect, _)| *rect)
            .collect()
    }
}

impl RenderBackend for CaptureBackend {
    fn begin_frame(&mut self) {}
    fn end_frame(&mut self) {}
    fn fill_rect(&mut self, rect: Rect, color: Color) {
        self.fills.push((self.on_screen(rect), color));
    }
    fn stroke_rect(&mut self, _: Rect, _: Color, _: f32) {}
    fn draw_text(&mut self, layout: &TextLayout, point: Point2D) {
        if let Some(run) = layout.runs().first() {
            let at = Point2D::new(point.x + run.origin.x, point.y + run.origin.y);
            self.texts.push((run.content.clone(), self.point(at)));
        }
    }
    fn clip_rect(&mut self, _: Rect) {}
    fn stroke_line(&mut self, _: Point2D, _: Point2D, _: Color, _: f32) {}
    fn fill_round_rect(&mut self, rect: Rect, _: f32, color: Color) {
        self.round_fills.push((self.on_screen(rect), color));
    }
    fn stroke_round_rect(&mut self, rect: Rect, _: f32, color: Color, _: f32) {
        self.round_strokes.push((self.on_screen(rect), color));
    }
    fn stroke_svg_path(&mut self, d: &str, at: Point2D, size: f32, _: Color, _: f32) {
        self.icons.push((d.to_owned(), self.point(at), size));
    }
    fn save(&mut self) {
        self.saved.push(self.offset);
    }
    fn restore(&mut self) {
        self.offset = self.saved.pop().unwrap_or(Point2D::ZERO);
    }
    fn translate(&mut self, by: Point2D) {
        self.offset = self.point(by);
    }
    fn resize(&mut self, _: u32, _: u32) {}
    fn dpi_scale(&self) -> f32 {
        1.0
    }
}

fn state_on(tab: AgentSettingsTab, density: ChromeDensity) -> EditorState {
    let mut state = EditorState::default();
    state.editor_ui.locale = de_i18n::Locale::EnUs;
    state.editor_ui.chrome_density = density;
    state.editor_ui.agent_settings_open = true;
    state.editor_ui.agent_settings.tab = tab;
    state
}

fn painted(state: &EditorState, now_ms: u64) -> (Rect, CaptureBackend) {
    let panel = AgentSettingsPanel::for_editor_at(state, now_ms);
    let rect = panel.rect(VIEWPORT.0, VIEWPORT.1);
    let mut backend = CaptureBackend::default();
    let mut cx = PaintCx {
        backend: &mut backend,
    };
    panel.paint(&mut cx, rect);
    (rect, backend)
}

fn hit_at(state: &EditorState, point: Point2D) -> AgentSettingsHit {
    let panel = AgentSettingsPanel::for_editor(state);
    panel.hit_test(panel.rect(VIEWPORT.0, VIEWPORT.1), point)
}

/// Scroll the page until a press can do `hit`; where that press is.
fn reach(state: &mut EditorState, hit: AgentSettingsHit) -> Option<Point2D> {
    let max = {
        let panel = AgentSettingsPanel::for_editor(state);
        panel.max_scroll(panel.rect(VIEWPORT.0, VIEWPORT.1))
    };
    let mut offset = 0.0;
    loop {
        state.editor_ui.agent_settings.scroll_y.offset = offset;
        let panel = AgentSettingsPanel::for_editor(state);
        let found = panel.point_for_hit(panel.rect(VIEWPORT.0, VIEWPORT.1), hit);
        if found.is_some() || offset >= max {
            return found;
        }
        offset = (offset + 120.0).min(max);
    }
}

/// Press whatever does `hit`.
fn press(state: &mut EditorState, hit: AgentSettingsHit) {
    assert!(reach(state, hit).is_some(), "{hit:?} is on the page");
    crate::widgets::agent_settings_press_flow::apply_agent_settings_hit(
        state,
        hit,
        de_editor_core::host_settings_commit::SettingsCommitScope::Operator,
        0,
    );
}
