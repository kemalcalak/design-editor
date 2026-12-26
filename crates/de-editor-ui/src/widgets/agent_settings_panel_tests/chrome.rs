//! The window's own parts: the sidebar, the close button and the foot.

use super::*;
use crate::widgets::agent_settings_panel_geometry::{close_rect, nav_item_rect};

fn center(rect: Rect) -> Point2D {
    Point2D::new(
        rect.origin.x + rect.size.x / 2.0,
        rect.origin.y + rect.size.y / 2.0,
    )
}

#[test]
fn the_sidebar_opens_every_page() {
    for density in ChromeDensity::ALL {
        let state = state_on(AgentSettingsTab::General, density);
        let (rect, backend) = painted(&state, 0);
        let _scope = crate::widgets::chrome_density::enter(density);
        for (index, (tab, name)) in [
            (AgentSettingsTab::General, "General"),
            (AgentSettingsTab::Agents, "Agents"),
            (AgentSettingsTab::Mcp, "MCP"),
            (AgentSettingsTab::Images, "Images"),
            (AgentSettingsTab::Fonts, "Fonts"),
            (AgentSettingsTab::Shortcuts, "Shortcuts"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = nav_item_rect(rect, index);
            assert_eq!(
                hit_at(&state, center(row)),
                AgentSettingsHit::SelectTab(tab)
            );
            let label = backend.text_at(name).expect(name);
            assert!(row.contains(label), "{name}: {label:?} in {row:?}");
        }
        // Below the pages the sidebar does nothing, and the window stays.
        let below = Point2D::new(rect.origin.x + 40.0, rect.origin.y + rect.size.y - 60.0);
        assert_eq!(hit_at(&state, below), AgentSettingsHit::Inside);
        assert_eq!(
            hit_at(&state, Point2D::new(2.0, 2.0)),
            AgentSettingsHit::Outside
        );
    }
}

#[test]
fn the_foot_names_the_version_and_what_the_update_check_said() {
    use de_editor_core::UpdateStatus;
    for (status, text) in [
        (UpdateStatus::Checking, "Checking…"),
        (UpdateStatus::UpToDate, "Up to date"),
        (UpdateStatus::Error, "Check failed"),
        (
            UpdateStatus::Available {
                version: "9.8.7".into(),
            },
            "Update available: 9.8.7",
        ),
    ] {
        // It stands on every page.
        let mut state = state_on(AgentSettingsTab::Fonts, ChromeDensity::Compact);
        state.editor_ui.update_status = status;
        let (rect, backend) = painted(&state, 0);
        let at = backend.text_at(text).expect(text);
        assert!(at.y > rect.origin.y + rect.size.y - 50.0 && at.x < rect.origin.x + 200.0);
        let version = format!("Design Editor {}", env!("CARGO_PKG_VERSION"));
        assert!(backend.text_at(&version).is_some(), "{version}");
    }
}

#[test]
fn the_close_button_closes_and_shows_hover_and_press() {
    let mut state = state_on(AgentSettingsTab::General, ChromeDensity::Compact);
    let (rect, backend) = painted(&state, 0);
    let close = close_rect(rect);
    assert_eq!(hit_at(&state, center(close)), AgentSettingsHit::Close);
    let last = backend.icons.last().expect("an icon");
    assert!(close.contains(last.1), "painted over the page");

    let theme = AgentSettingsPanel::for_editor(&state).theme;
    let wash = |state: &EditorState| {
        let (_, backend) = painted(state, 0);
        let mut fills = backend.round_fills.iter();
        fills.find(|(fill, _)| *fill == close).map(|(_, c)| *c)
    };
    assert_eq!(wash(&state), None);
    state.editor_ui.agent_settings.hover_agent_settings_close = true;
    assert_eq!(wash(&state), Some(theme.button_hover));
    state.editor_ui.pressed_button =
        Some(ButtonPressTarget::AgentSettings(AgentSettingsButton::Close));
    let pressed = theme.button_hover.with_alpha(theme.button_hover.a * 1.8);
    assert_eq!(wash(&state), Some(pressed));
}

/// No page ends flush with its last row, and none scrolls into emptiness.
#[test]
fn a_short_window_scrolls_every_page_to_its_end() {
    for density in ChromeDensity::ALL {
        for tab in AgentSettingsTab::ALL {
            let state = state_on(tab, density);
            let panel = AgentSettingsPanel::for_editor(&state);
            let rect = panel.rect(700.0, 420.0);
            assert!(rect.size.x <= 700.0 && rect.size.y <= 420.0);
            let content = panel.resolved_content_viewport(rect);
            assert!(content.size.x > 300.0 && content.size.y > 200.0);
            let height = panel.content_height_at(content.size.x);
            let max = panel.max_scroll(rect);
            assert!((max - (height - content.size.y).max(0.0)).abs() < 0.01);
        }
    }
}

/// A key without a translation is painted as itself.
#[test]
fn no_page_paints_a_string_key() {
    for tab in AgentSettingsTab::ALL {
        let (_, backend) = painted(&state_on(tab, ChromeDensity::Compact), 0);
        for (text, _) in &backend.texts {
            assert!(!text.starts_with("settings."), "{tab:?}: {text}");
        }
    }
}
