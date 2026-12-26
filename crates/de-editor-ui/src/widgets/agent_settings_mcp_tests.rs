//! Geometry and hit-test contract for the v2 MCP tab.

use super::*;

fn content() -> Rect {
    Rect::xywh(300.0, 150.0, 620.0, 600.0)
}

fn center(rect: Rect) -> Point2D {
    Point2D::new(
        rect.origin.x + rect.size.x / 2.0,
        rect.origin.y + rect.size.y / 2.0,
    )
}

fn action(row: Rect) -> Rect {
    action_rect(row, &mut LabelWidths::cached(), false, Locale::EnUs)
}

#[test]
fn the_collapsed_list_shows_six_agents_then_every_agent() {
    let mut settings = AgentSettings::default();
    assert_eq!(agent_rows(content(), &settings).len(), COLLAPSED_ROWS);
    settings.mcp_show_all_agents = true;
    assert_eq!(
        agent_rows(content(), &settings).len(),
        McpCli::DISPLAY.len()
    );
}

#[test]
fn rows_route_set_up_expand_and_copy() {
    let mut settings = AgentSettings::default();
    let rows = agent_rows(content(), &settings);
    let codex = rows[1];
    assert_eq!(
        hit_test(
            content(),
            &settings,
            Locale::EnUs,
            center(action(codex.row))
        ),
        McpHit::ToggleCli(codex.cli)
    );
    assert_eq!(
        hit_test(content(), &settings, Locale::EnUs, center(codex.row)),
        McpHit::ExpandCli(codex.cli)
    );

    settings.mcp_expanded_agent = Some(codex.cli);
    let rows = agent_rows(content(), &settings);
    let open = rows[1];
    assert!(open.snippet.size.y > 0.0);
    assert_eq!(
        hit_test(
            content(),
            &settings,
            Locale::EnUs,
            center(snippet_copy_rect(open.snippet))
        ),
        McpHit::CopySnippet(open.cli)
    );
    // The expanded snippet pushes the next row down.
    assert!(rows[2].row.origin.y >= open.snippet.origin.y + open.snippet.size.y);
}

/// The endpoint's well holds its whole address beside the copy button.
#[test]
fn the_endpoint_fits_its_well_in_a_narrow_window() {
    let settings = AgentSettings::default();
    let url = settings.mcp_endpoint_url();
    for width in [330.0, 620.0] {
        let content = Rect::xywh(300.0, 150.0, width, 600.0);
        let well = endpoint_field_rect(content, &url);
        assert!(well.origin.x > content.origin.x);
        assert!(well.origin.x + well.size.x <= endpoint_copy_rect(content).origin.x);
    }
}

#[test]
fn content_height_grows_with_the_full_list_and_an_open_snippet() {
    let mut settings = AgentSettings::default();
    let collapsed = content_height_at(&settings, 620.0);
    settings.mcp_expanded_agent = Some(McpCli::DISPLAY[0]);
    let open = content_height_at(&settings, 620.0);
    assert!(open > collapsed);
    assert!(content_height_at(&settings, 340.0) > open, "it wraps more");
    settings.mcp_show_all_agents = true;
    assert!(content_height_at(&settings, 620.0) > open);
}

/// Set up and Remove are as wide as their word, and end where the row does.
#[test]
fn an_agents_action_fits_its_label_in_every_locale() {
    use crate::widgets::label_fit_test_support::fresh_backend;
    use crate::widgets::text_metrics::measure_chrome_weighted;
    let mut backend = fresh_backend();
    let row = server_row_rect(content(), 0);
    for locale in Locale::ALL {
        for (enabled, key) in [(false, "home.mcp.setUp"), (true, "home.mcp.remove")] {
            let label = de_i18n::translate(locale, key);
            let need = measure_chrome_weighted(&mut backend, label, 12.0, 600);
            let rect = action_rect(
                row,
                &mut LabelWidths::measuring(&mut backend),
                enabled,
                locale,
            );
            assert!(rect.size.x >= need + 16.0, "{locale:?} {label}");
            assert_eq!(rect.origin.x + rect.size.x, row.origin.x + row.size.x);
            let pressed = action_rect(row, &mut LabelWidths::cached(), enabled, locale);
            assert_eq!(pressed, rect, "pressed where it is painted");
        }
    }
}
