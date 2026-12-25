//! Agent-settings modal press tests for the native host — shared
//! geometry fixtures plus the module spine.
//!
//! The grouped test bodies live in the sibling `agent_settings_tests/`
//! directory so every file stays under the repo's 800-line cap.

use super::WidgetHostNative;
use de_editor_core::agent_settings::{
    AcpAgentField, AgentSettingsTab, BuiltinAgentField, ImageGenField, ImageGenProvider,
    ImageSearchField, ImageTestStatus, SettingsFocus,
};
use de_editor_core::{AgentSettingsButton, BuiltinAgentPresetKey, ButtonPressTarget};
use de_editor_ui::widgets::agent_settings_panel::{AgentSettingsHit, AgentSettingsPanel};
use de_editor_ui::Point2D;

/// The settings modal is a wide, tall workspace; these fixtures press
/// absolute rects deep in the Agents tab, so they run in a window big
/// enough to keep the whole body above the fold.
pub(super) const VIEWPORT_W: f32 = 1200.0;
pub(super) const VIEWPORT_H: f32 = 1000.0;

mod agents;
mod general;
mod hover;
mod images;
mod install_copy;
mod mcp_general;
mod mcp_servers;

/// Scroll the open page down, the way a user would, until a press can do
/// `hit`; where that press is, or `None` when nothing on the page does it.
pub(super) fn find_hit(host: &mut WidgetHostNative, hit: AgentSettingsHit) -> Option<Point2D> {
    let mut scroll = 0.0_f32;
    loop {
        host.editor_state_mut()
            .editor_ui
            .agent_settings
            .scroll_y
            .offset = scroll;
        let panel = AgentSettingsPanel::for_editor(host.editor_state());
        let rect = panel.rect(VIEWPORT_W, VIEWPORT_H);
        let (point, max) = (panel.point_for_hit(rect, hit), panel.max_scroll(rect));
        if point.is_some() || scroll >= max {
            return point;
        }
        scroll = (scroll + 24.0).min(max);
    }
}

/// Press wherever the panel resolves to `hit`. Panics when no scroll offset
/// shows it, so a control that moved out of reach fails loudly instead of
/// the press landing somewhere else.
pub(super) fn press_hit(host: &mut WidgetHostNative, hit: AgentSettingsHit) -> bool {
    let point = find_hit(host, hit)
        .unwrap_or_else(|| panic!("no scroll offset shows a control that resolves to {hit:?}"));
    host.dispatch_agent_settings_press(point.x, point.y, VIEWPORT_W, VIEWPORT_H)
}

/// A host whose Settings stand on the Agents page.
pub(super) fn agents_host() -> WidgetHostNative {
    let mut host = WidgetHostNative::new();
    let settings = &mut host.editor_state_mut().editor_ui.agent_settings;
    settings.tab = AgentSettingsTab::Agents;
    host
}

/// Settings open on `tab`, over the editor or over Home, in each density.
fn each_surface(tab: AgentSettingsTab, test: impl Fn(&mut WidgetHostNative)) {
    for density in de_editor_core::chrome_metrics::ChromeDensity::ALL {
        for home in [false, true] {
            let mut host = WidgetHostNative::new();
            host.publish_viewport_geometry(VIEWPORT_W, VIEWPORT_H);
            let ui = &mut host.editor_state_mut().editor_ui;
            ui.home.visible = home;
            ui.chrome_density = density;
            ui.agent_settings_open = true;
            ui.agent_settings.tab = tab;
            test(&mut host);
        }
    }
}

/// A whole click on what does `hit`, through the host's own press ladder.
fn click(host: &mut WidgetHostNative, hit: AgentSettingsHit) {
    let point = find_hit(host, hit).unwrap_or_else(|| panic!("{hit:?} is on the page"));
    click_at(host, point);
}

fn click_at(host: &mut WidgetHostNative, point: Point2D) {
    assert!(host.apply_press(point.x, point.y, VIEWPORT_W, VIEWPORT_H));
    host.apply_release_with_viewport(VIEWPORT_W, VIEWPORT_H);
}

fn type_text(host: &mut WidgetHostNative, text: &str) {
    for c in text.chars() {
        assert!(host.apply_text(c), "{c:?} is taken");
    }
}

#[test]
fn escape_blurs_focus_before_hiding_settings_and_releases_text_owner() {
    let mut host = WidgetHostNative::new();
    let original_port = host.editor_state().editor_ui.agent_settings.mcp_server.port;
    {
        let ui = &mut host.editor_state_mut().editor_ui;
        ui.agent_settings_open = true;
        ui.agent_settings.focus = Some(SettingsFocus::McpPort);
        ui.settings_input.set_text("4321");
    }

    // Settings follows the host's one-layer-per-Escape contract: first the
    // field (discarding its draft), then the modal.
    assert!(host.apply_escape());
    assert!(host.editor_state().editor_ui.agent_settings_open);
    assert_eq!(
        host.editor_state().editor_ui.agent_settings.mcp_server.port,
        original_port
    );
    assert!(host.editor_state().editor_ui.agent_settings.focus.is_none());
    assert!(host.apply_escape());

    let ui = &host.editor_state().editor_ui;
    assert!(!ui.agent_settings_open);
    assert!(ui.agent_settings.focus.is_none());
    assert!(!host.input_active());
    assert!(!host.apply_text('9'));
    assert_eq!(
        host.editor_state().editor_ui.agent_settings.mcp_server.port,
        original_port
    );
}
