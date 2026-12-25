//! The tool rail and the file pill's page list (#402) through the host's own
//! presses, hover, wheel and keys, in both densities.

use super::WidgetHostNative;
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::command_palette::PaletteMode;
use de_editor_core::{ChromeButton, Tool, ToolSlot, ToolbarHover};
use de_editor_ui::widgets::chrome_tooltip::button_anchor;
use de_editor_ui::widgets::home_surface::HomeGlyph;
use de_editor_ui::widgets::page_menu;
use de_editor_ui::widgets::shape_picker::{ShapeChoice, ShapePicker};
use de_editor_ui::widgets::toolbar::{ToolbarAction, ToolbarItem};
use de_editor_ui::widgets::Toolbar;
use de_editor_ui::{Point2D, Rect};

const W: f32 = 1200.0;
const H: f32 = 800.0;

fn hosts() -> impl Iterator<Item = WidgetHostNative> {
    ChromeDensity::ALL.into_iter().map(|density| {
        let mut host = WidgetHostNative::new();
        host.editor_state.editor_ui.home.hide();
        host.editor_state.editor_ui.set_chrome_density(density);
        host.last_viewport_w = W;
        host.last_viewport_h = H;
        host
    })
}

fn centre(r: Rect) -> (f32, f32) {
    (r.origin.x + r.size.x / 2.0, r.origin.y + r.size.y / 2.0)
}

fn press(host: &mut WidgetHostNative, (x, y): (f32, f32)) {
    assert!(host.apply_press(x, y, W, H));
    host.apply_release_with_viewport(W, H);
}

fn slot(host: &WidgetHostNative, slot: ToolSlot) -> (f32, f32) {
    let rail = host.toolbar_rect(W, H);
    centre(
        Toolbar::for_editor(&host.editor_state)
            .slot_rect(rail, slot)
            .expect("slot"),
    )
}

/// The centre of the open menu's row for `tool`.
fn row(host: &WidgetHostNative, tool: Tool) -> (f32, f32) {
    let panel = host.shape_picker_rect(W, H);
    let picker = ShapePicker::for_editor_ui(&host.editor_state.editor_ui);
    let x = panel.origin.x + panel.size.x / 2.0;
    (0..panel.size.y as i32)
        .map(|dy| (x, panel.origin.y + dy as f32))
        .filter(|&(x, y)| {
            picker.hit_test(panel, Point2D::new(x, y)) == Some(ShapeChoice::Tool(tool))
        })
        .nth(8)
        .expect("a row for the tool")
}

#[test]
fn every_grouped_tool_is_two_presses_away() {
    for mut host in hosts() {
        for (group, tools) in [
            (
                ToolSlot::Shapes,
                &[
                    Tool::Ellipse,
                    Tool::Polygon,
                    Tool::Star,
                    Tool::Line,
                    Tool::Browser,
                    Tool::Rect,
                ][..],
            ),
            (ToolSlot::Draw, &[Tool::Pencil, Tool::Pen][..]),
        ] {
            for &tool in tools {
                let (x, y) = slot(&host, group);
                assert!(host.apply_right_press(x, y, W, H));
                assert!(host.editor_state.editor_ui.shape_picker.open);
                let at = row(&host, tool);
                assert!(host.apply_cursor_move(at.0, at.1), "{tool:?} row hover");
                press(&mut host, at);
                assert_eq!(host.editor_state.tool, tool);
                assert!(!host.editor_state.editor_ui.shape_picker.open);

                // The slot carries it: one press brings it back.
                host.apply_set_tool(Tool::Select);
                let at = slot(&host, group);
                press(&mut host, at);
                assert_eq!(host.editor_state.tool, tool);
                assert!(!host.editor_state.editor_ui.shape_picker.open);
            }
        }
    }
}

#[test]
fn a_press_on_the_slot_that_is_on_opens_and_closes_its_menu() {
    for mut host in hosts() {
        host.apply_set_tool(Tool::Pencil);
        let at = slot(&host, ToolSlot::Draw);
        press(&mut host, at);
        assert!(host.editor_state.editor_ui.shape_picker.open);
        assert_eq!(host.editor_state.editor_ui.tool_slots.menu, ToolSlot::Draw);
        // The menu is Pen and Pencil only, beside its own slot.
        let panel = host.shape_picker_rect(W, H);
        assert!(panel.origin.y < at.1 && panel.origin.x > at.0);
        assert!(host.apply_escape());
        assert!(!host.editor_state.editor_ui.shape_picker.open);
        assert_eq!(host.editor_state.tool, Tool::Pencil);
    }
}

#[test]
fn the_last_button_opens_the_command_palette() {
    for mut host in hosts() {
        let toolbar = Toolbar::for_editor(&host.editor_state);
        assert_eq!(
            toolbar.items.last(),
            Some(&ToolbarItem::Action(
                ToolbarAction::OpenCommandPalette,
                HomeGlyph::Command
            ))
        );
        let rail = host.toolbar_rect(W, H);
        let at = (
            rail.origin.x + rail.size.x / 2.0,
            rail.origin.y + rail.size.y - 16.0,
        );
        host.apply_cursor_move(at.0, at.1);
        assert_eq!(
            host.editor_state.editor_ui.toolbar_hover,
            Some(ToolbarHover::Action(
                de_editor_core::ToolbarAction::OpenCommandPalette
            ))
        );
        press(&mut host, at);
        let palette = host.editor_state.editor_ui.command_palette.as_ref();
        assert_eq!(palette.expect("open").mode, PaletteMode::Commands);
    }
}

#[test]
fn the_panel_toggle_is_the_rails_first_button() {
    for mut host in hosts() {
        let rail = host.toolbar_rect(W, H);
        let toggle = button_anchor(&host.editor_state, W, H, ChromeButton::TogglePanel).unwrap();
        assert!(rail.contains(toggle.origin));
        press(&mut host, centre(toggle));
        assert!(host.editor_state.editor_ui.sidebar_open);
    }
}

fn three_pages(host: &mut WidgetHostNative, extra: usize) {
    let names = ["Home", "Pricing", "Checkout"];
    let mut pages: Vec<String> = names
        .iter()
        .enumerate()
        .map(|(i, name)| page_json(i, name))
        .collect();
    pages.extend((0..extra).map(|i| page_json(i + 3, &format!("Extra {i}"))));
    let json = format!(
        r#"{{"version":"1.0.0","children":[],"pages":[{}]}}"#,
        pages.join(",")
    );
    host.editor_state.doc = serde_json::from_str(&json).expect("doc");
    host.mark_dirty();
}

fn page_json(i: usize, name: &str) -> String {
    let x = i * 4000;
    format!(
        r#"{{"id":"p{i}","name":"{name}","children":[{{"type":"frame","id":"f{i}","x":{x},"y":0,"width":400,"height":300}}]}}"#
    )
}

fn page_row(host: &WidgetHostNative, index: usize) -> (f32, f32) {
    let panel = page_menu::open_rect(&host.editor_state, W, H).expect("open list");
    (
        panel.origin.x + 40.0,
        panel.origin.y + 30.0 * (index as f32 + 0.5),
    )
}

#[test]
fn the_page_list_switches_pages_and_frames_the_new_one() {
    for mut host in hosts() {
        three_pages(&mut host, 0);
        let name = button_anchor(&host.editor_state, W, H, ChromeButton::TogglePageMenu).unwrap();
        press(&mut host, centre(name));
        assert!(host.editor_state.editor_ui.page_menu.open);
        let before = host.editor_state.viewport;
        let at = page_row(&host, 2);
        assert!(host.apply_cursor_move(at.0, at.1));
        assert_eq!(host.editor_state.editor_ui.page_menu.hover, Some(2));
        press(&mut host, at);
        assert_eq!(host.editor_state.ui.active_page_index, 2);
        assert!(!host.editor_state.editor_ui.page_menu.open);
        assert_ne!(host.editor_state.viewport, before, "the new page is framed");
        assert_eq!(page_menu::active_page_name(&host.editor_state), "Checkout");
        assert!(
            !host.editor_state.history.can_undo(),
            "a view change, not an edit"
        );
    }
}

#[test]
fn the_page_list_closes_on_escape_outside_and_when_another_menu_opens() {
    for mut host in hosts() {
        three_pages(&mut host, 0);
        let name = button_anchor(&host.editor_state, W, H, ChromeButton::TogglePageMenu).unwrap();
        press(&mut host, centre(name));
        assert!(host.apply_escape());
        assert!(!host.editor_state.editor_ui.page_menu.open);

        press(&mut host, centre(name));
        press(&mut host, (700.0, 500.0));
        assert!(!host.editor_state.editor_ui.page_menu.open);
        assert_eq!(host.editor_state.ui.active_page_index, 0);

        press(&mut host, centre(name));
        de_editor_core::host_press_transitions::toggle_file_menu(&mut host.editor_state.editor_ui);
        assert!(!host.editor_state.editor_ui.page_menu.open);
    }
}

/// The running session plays one page: the list closes when it starts and
/// does not open over it.
#[test]
fn the_page_list_is_shut_while_previewing() {
    for mut host in hosts() {
        three_pages(&mut host, 0);
        let name = button_anchor(&host.editor_state, W, H, ChromeButton::TogglePageMenu).unwrap();
        press(&mut host, centre(name));
        assert!(host.editor_state.editor_ui.page_menu.open);
        assert!(host.toggle_preview_with_cached_viewport());
        assert!(host.preview.is_some());
        assert!(!host.editor_state.editor_ui.page_menu.open);
        if let Some(name) = button_anchor(&host.editor_state, W, H, ChromeButton::TogglePageMenu) {
            press(&mut host, centre(name));
        }
        assert!(!host.editor_state.editor_ui.page_menu.open);
        assert_eq!(host.editor_state.ui.active_page_index, 0);
        assert!(host.apply_escape());
        assert!(!host.editor_state.editor_ui.preview.mode);
    }
}

#[test]
fn the_page_list_opens_at_the_page_on_show() {
    for mut host in hosts() {
        three_pages(&mut host, 30);
        assert!(host.editor_state.set_active_page(25));
        host.mark_dirty();
        let name = button_anchor(&host.editor_state, W, H, ChromeButton::TogglePageMenu).unwrap();
        press(&mut host, centre(name));
        let panel = page_menu::open_rect(&host.editor_state, W, H).expect("open list");
        let offset = host.editor_state.editor_ui.page_menu.scroll.offset;
        let row = 25.0 * 30.0 - offset;
        assert!(row >= 0.0 && row + 30.0 <= panel.size.y, "row at {row}");
    }
}

#[test]
fn a_long_page_list_scrolls_instead_of_zooming_the_canvas() {
    for mut host in hosts() {
        three_pages(&mut host, 12);
        let name = button_anchor(&host.editor_state, W, H, ChromeButton::TogglePageMenu).unwrap();
        press(&mut host, centre(name));
        let before = host.editor_state.viewport;
        let at = page_row(&host, 4);
        host.apply_wheel(at.0, at.1, -90.0, W, H);
        assert_eq!(host.editor_state.editor_ui.page_menu.scroll.offset, 90.0);
        assert_eq!(host.editor_state.viewport, before);
        press(&mut host, at);
        assert_eq!(host.editor_state.ui.active_page_index, 7);
    }
}
