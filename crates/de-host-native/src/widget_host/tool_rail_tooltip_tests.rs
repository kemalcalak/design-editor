//! The tool rail's hover tooltips (#402) through the host's own cursor and
//! presses, in both densities.

use super::WidgetHostNative;
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::{Tool, ToolSlot, ToolbarHover};
use de_editor_ui::widgets::chrome_tooltip::TOOLTIP_DWELL_MS;
use de_editor_ui::widgets::Toolbar;

const W: f32 = 1200.0;
const H: f32 = 800.0;
const START: u64 = 1_000;

fn hosts() -> impl Iterator<Item = WidgetHostNative> {
    ChromeDensity::ALL.into_iter().map(|density| {
        let mut host = WidgetHostNative::new();
        host.editor_state.editor_ui.home.hide();
        host.editor_state.editor_ui.set_chrome_density(density);
        host.last_viewport_w = W;
        host.last_viewport_h = H;
        host.set_now_ms(START);
        host
    })
}

fn at(host: &WidgetHostNative, item: ToolbarHover) -> (f32, f32) {
    let rail = host.toolbar_rect(W, H);
    let (_, r) = Toolbar::for_editor(&host.editor_state)
        .hovered_item(rail, item)
        .expect("on the rail");
    (r.origin.x + r.size.x / 2.0, r.origin.y + r.size.y / 2.0)
}

fn hover(host: &mut WidgetHostNative, item: ToolbarHover) {
    let (x, y) = at(host, item);
    host.apply_cursor_move(x, y);
}

#[test]
fn a_resting_pointer_earns_the_tooltip_and_the_wake_that_paints_it() {
    for mut host in hosts() {
        hover(&mut host, ToolbarHover::Tool(Tool::Frame));
        assert!(!host.chrome_tooltip_showing());
        assert_eq!(
            host.next_animation_deadline_ms(),
            Some(START + TOOLTIP_DWELL_MS)
        );
        host.set_now_ms(START + TOOLTIP_DWELL_MS);
        assert!(host.chrome_tooltip_showing());
        // The next button answers at once.
        hover(&mut host, ToolbarHover::Tool(Tool::Text));
        assert!(host.chrome_tooltip_showing());
        host.apply_cursor_move(W / 2.0, H / 2.0);
        assert!(!host.chrome_tooltip_showing());
    }
}

#[test]
fn a_press_and_an_open_menu_end_the_tooltip() {
    for mut host in hosts() {
        hover(&mut host, ToolbarHover::Tool(Tool::Text));
        host.set_now_ms(START + TOOLTIP_DWELL_MS);
        assert!(host.chrome_tooltip_showing());
        let (x, y) = at(&host, ToolbarHover::Tool(Tool::Text));
        assert!(host.apply_press(x, y, W, H));
        host.apply_release_with_viewport(W, H);
        assert!(!host.chrome_tooltip_showing());
        assert_eq!(host.editor_state.tool, Tool::Text);

        // Back on the rail: a slot, whose menu then takes over.
        host.apply_cursor_move(W / 2.0, H / 2.0);
        let shapes = host
            .editor_state
            .editor_ui
            .tool_slots
            .tool(ToolSlot::Shapes);
        hover(&mut host, ToolbarHover::Tool(shapes));
        host.set_now_ms(START + TOOLTIP_DWELL_MS * 3);
        assert!(host.chrome_tooltip_showing());
        let (x, y) = at(&host, ToolbarHover::Tool(shapes));
        assert!(host.apply_right_press(x, y, W, H));
        assert!(host.editor_state.editor_ui.shape_picker.open);
        assert!(!host.chrome_tooltip_showing());
    }
}
