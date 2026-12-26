//! The left panel (#402) as a user drives it: its tabs, the close button,
//! where the tool rail stands, and the page list and layer tree through the
//! host's real press, drag and hover paths, in both densities.

use super::super::WidgetHostNative;
use de_editor_core::chrome_metrics::{ChromeDensity, LEFT_PANEL_WIDTH};
use de_editor_core::command_palette::PaletteMode;
use de_editor_core::{EditorState, LeftPanelTab, NodeId, PenNodeExt};
use de_editor_ui::widgets::floating_panels::panel_toggle_rect;
use de_editor_ui::widgets::host_canvas_geometry::{layer_panel_rect, toolbar_rect};
use de_editor_ui::widgets::slides_panel_flow::tab_row;
use de_editor_ui::widgets::{AIChatHit, AIChatPlaceholder, LayerPanelHit};
use de_editor_ui::{Point2D, Rect};

const VW: f32 = 1440.0;
const VH: f32 = 900.0;
const DOC: &str = r#"{"version":"1.0.0","children":[],"pages":[
    {"id":"p1","name":"Home","children":[
        {"type":"frame","id":"a","name":"Header","x":600,"y":100,"width":200,"height":80},
        {"type":"frame","id":"b","name":"Hero","x":600,"y":200,"width":200,"height":80},
        {"type":"frame","id":"c","name":"Footer","x":600,"y":300,"width":200,"height":80}]},
    {"id":"p2","name":"Pricing","children":[
        {"type":"frame","id":"d","name":"Plans","x":0,"y":0,"width":200,"height":80}]}
]}"#;

fn host(density: ChromeDensity, open: bool) -> WidgetHostNative {
    let mut host = WidgetHostNative::new();
    let document = jian_ops_schema::load_str(DOC).expect("fixture").value;
    *host.editor_state_mut() = EditorState::from_document(document);
    let ui = &mut host.editor_state_mut().editor_ui;
    ui.chrome_density = density;
    ui.sidebar_open = open;
    host.last_viewport_w = VW;
    host.last_viewport_h = VH;
    host.mark_paint_dirty_for_test();
    host
}

fn centre(rect: Rect) -> Point2D {
    rect.origin + rect.size * 0.5
}

fn click(host: &mut WidgetHostNative, p: Point2D) {
    host.apply_cursor_move(p.x, p.y);
    assert!(host.apply_press(p.x, p.y, VW, VH), "{p:?} takes the press");
    host.apply_release_with_viewport(VW, VH);
}

/// Let a running open / close slide finish.
fn settle(host: &mut WidgetHostNative) {
    host.editor_state_mut().editor_ui.tick_panel_motion(10_000);
}

/// Where the tree answers `want`, scanned over the rect it is painted in.
fn find(host: &WidgetHostNative, want: LayerPanelHit) -> Point2D {
    let panel = host.layer_panel();
    let rect = host.layers_content_rect(VH);
    let steps = |len: f32| (0..(len / 3.0) as usize).map(|i| i as f32 * 3.0 + 1.0);
    let mut hits = Vec::new();
    for y in steps(rect.size.y.min(400.0)) {
        for x in steps(rect.size.x) {
            let p = rect.origin + Point2D::new(x, y);
            if panel.hit_test(rect, p).as_ref() == Some(&want) {
                hits.push(p);
            }
        }
    }
    assert!(!hits.is_empty(), "{want:?} is on show");
    hits[hits.len() / 2]
}

fn row(id: &str) -> LayerPanelHit {
    LayerPanelHit::Layer(NodeId::new(id))
}

#[test]
fn a_fresh_editor_opens_with_the_panel_shut_at_the_new_width() {
    let ui = &WidgetHostNative::new().editor_state.editor_ui;
    assert!(!ui.sidebar_open);
    assert_eq!(ui.layer_panel_width, LEFT_PANEL_WIDTH);
}

#[test]
fn one_button_opens_and_closes_the_panel_and_the_rail_follows() {
    for density in ChromeDensity::ALL {
        let mut host = host(density, false);
        let rail = |host: &WidgetHostNative| toolbar_rect(host.editor_state(), VW, VH, 200.0);
        let at_edge = rail(&host);
        let canvas = host.canvas_region(VW, VH);

        let toggle = centre(panel_toggle_rect(host.editor_state()));
        click(&mut host, toggle);
        settle(&mut host);
        assert!(host.editor_state().editor_ui.sidebar_open);
        let card = layer_panel_rect(host.editor_state(), VH);
        let beside = rail(&host);
        assert!(beside.origin.x > card.origin.x + card.size.x);
        assert_eq!(beside.origin.y, card.origin.y);
        assert_eq!(host.canvas_region(VW, VH), canvas, "the canvas stays put");

        let close = panel_toggle_rect(host.editor_state());
        assert!(close.origin.x + close.size.x < card.origin.x + card.size.x);
        click(&mut host, centre(close));
        settle(&mut host);
        assert!(!host.editor_state().editor_ui.sidebar_open);
        assert_eq!(rail(&host), at_edge);
    }
}

#[test]
fn every_tab_answers_its_press() {
    for density in ChromeDensity::ALL {
        let mut host = host(density, true);
        for tab in [
            LeftPanelTab::Chat,
            LeftPanelTab::Components,
            LeftPanelTab::Images,
            LeftPanelTab::Slides,
            LeftPanelTab::Layers,
        ] {
            let card = layer_panel_rect(host.editor_state(), VH);
            let row = tab_row(host.editor_state(), card).expect("tab row");
            click(&mut host, centre(row.rect_of(tab)));
            assert_eq!(host.editor_state().editor_ui.slides_panel.tab, tab);
            assert!(host.editor_state().editor_ui.sidebar_open);
        }
    }
}

#[test]
fn page_and_layer_rows_select_rename_and_toggle() {
    for density in ChromeDensity::ALL {
        let mut host = host(density, true);
        let hero = find(&host, row("b"));
        click(&mut host, hero);
        assert_eq!(host.editor_state().selection.anchor, NodeId::new("b"));

        // Selected, the row offers its eye without a hover.
        let eye = find(&host, LayerPanelHit::ToggleHidden(NodeId::new("b")));
        click(&mut host, eye);
        let hidden = |host: &WidgetHostNative| {
            let state = host.editor_state();
            let node =
                de_editor_core::walkers::find_node(state.active_children(), &NodeId::new("b"));
            node.expect("node").base().visible == Some(false)
        };
        assert!(hidden(&host));

        // Off the row, the closed eye stays and shows the layer again.
        host.editor_state_mut().clear_selection();
        host.apply_cursor_move(900.0, 700.0);
        let eye = find(&host, LayerPanelHit::ToggleHidden(NodeId::new("b")));
        click(&mut host, eye);
        assert!(!hidden(&host));

        host.set_now_ms(10_000);
        let page = find(&host, LayerPanelHit::Page(1));
        click(&mut host, page);
        assert_eq!(host.editor_state().ui.active_page_index, 1);
        let page = find(&host, LayerPanelHit::Page(1));
        host.set_now_ms(10_100);
        click(&mut host, page);
        assert!(
            host.editor_state().ui.layer_rename.is_some(),
            "renames in place"
        );
    }
}

#[test]
fn a_row_drags_to_a_new_place() {
    for density in ChromeDensity::ALL {
        let mut host = host(density, true);
        let from = find(&host, row("a"));
        let to = find(&host, row("c"));
        assert!(host.apply_press(from.x, from.y, VW, VH));
        host.apply_cursor_move(from.x, from.y + 8.0);
        host.apply_cursor_move(to.x, to.y + 10.0);
        host.apply_release_with_viewport(VW, VH);
        let order: Vec<_> = host
            .editor_state()
            .active_children()
            .iter()
            .map(|node| node.base().id.clone())
            .collect();
        assert_eq!(order, ["b", "c", "a"], "{density:?}");
    }
}

#[test]
fn the_layers_search_opens_find_layers() {
    for density in ChromeDensity::ALL {
        let mut host = host(density, true);
        let search = find(&host, LayerPanelHit::Search);
        click(&mut host, search);
        let palette = host.editor_state().editor_ui.command_palette.as_ref();
        assert_eq!(
            palette.map(|palette| palette.mode),
            Some(PaletteMode::FindLayers)
        );
    }
}

/// 640 px is the desktop's smallest window: the panel, the rail beside it
/// and the canvas between stay apart, and the way back is in reach.
#[test]
fn the_smallest_window_keeps_the_rail_and_the_close_button() {
    for density in ChromeDensity::ALL {
        let host = host(density, true);
        let state = host.editor_state();
        let card = layer_panel_rect(state, 400.0);
        let rail = toolbar_rect(state, 640.0, 400.0, 200.0);
        assert!(rail.origin.x >= card.origin.x + card.size.x);
        assert!(rail.origin.x + rail.size.x <= 640.0);
        let close = panel_toggle_rect(state);
        assert!(close.origin.x + close.size.x <= card.origin.x + card.size.x);
    }
}

/// Where the docked chat answers `want`.
fn chat_point(host: &WidgetHostNative, want: &AIChatHit) -> Point2D {
    let rect = host.ai_chat_rect(VW, VH).expect("the panel shows the chat");
    let panel = AIChatPlaceholder::from_editor(host.editor_state()).owned_by(host.chat_panel_owner);
    let steps = |len: f32| (0..(len / 3.0) as usize).map(|i| i as f32 * 3.0 + 1.0);
    let mut hits = Vec::new();
    for y in steps(rect.size.y) {
        for x in steps(rect.size.x) {
            let p = rect.origin + Point2D::new(x, y);
            if panel.hit_test(rect, p).as_ref() == Some(want) {
                hits.push(p);
            }
        }
    }
    assert!(!hits.is_empty(), "{want:?} is on show");
    hits[hits.len() / 2]
}

#[test]
fn the_agent_tab_holds_the_chat_and_its_composer() {
    for density in ChromeDensity::ALL {
        let mut host = host(density, true);
        host.editor_state_mut().editor_ui.slides_panel.tab = LeftPanelTab::Chat;
        let card = layer_panel_rect(host.editor_state(), VH);
        let chat = host.ai_chat_rect(VW, VH).expect("docked chat");
        assert_eq!(chat.origin.x, card.origin.x);
        assert_eq!(chat.origin.y + chat.size.y, card.origin.y + card.size.y);

        // Typing goes to the draft, and "@" opens the mention popup on it.
        let field = chat_point(&host, &AIChatHit::FocusInput);
        click(&mut host, field);
        assert!(host.editor_state().chat.focused);
        "Use".chars().for_each(|c| assert!(host.apply_text(c)));
        let caret = host.ime_anchor_rect(VW, VH).expect("a caret");
        assert!(card.contains(caret.origin), "{density:?}: {caret:?}");
        let mention = chat_point(&host, &AIChatHit::InsertMention);
        click(&mut host, mention);
        assert_eq!(host.editor_state().chat.input.text(), "Use @");
        assert!(host.editor_state().chat.mention_popup.is_some());
        host.editor_state_mut().chat.input.set_text("");
        host.editor_state_mut().sync_chat_mentions();

        // "+" holds what the context button used to open.
        let plus = chat_point(&host, &AIChatHit::TogglePlusMenu);
        click(&mut host, plus);
        assert!(host.editor_state().editor_ui.chat_plus_menu_open);
        let context = chat_point(&host, &AIChatHit::ToggleContextPanel);
        click(&mut host, context);
        assert!(host.editor_state().editor_ui.chat_context_panel_open);
        // A press outside it closes it.
        click(&mut host, chat.origin + Point2D::new(120.0, 70.0));
        assert!(!host.editor_state().editor_ui.chat_context_panel_open);

        // The title row: a new chat, then the list of earlier ones.
        let chats = host.editor_state().chat.tabs().len();
        let answer = de_editor_core::ChatMessage::assistant("Done.");
        host.editor_state_mut().chat.messages.push(answer);
        let history = chat_point(&host, &AIChatHit::ToggleSessionMenu);
        click(&mut host, history);
        assert!(host.editor_state().editor_ui.chat_session_menu_open);
        click(&mut host, history);
        assert!(!host.editor_state().editor_ui.chat_session_menu_open);
        let new_chat = chat_point(&host, &AIChatHit::NewChat);
        click(&mut host, new_chat);
        assert_eq!(host.editor_state().chat.tabs().len(), chats + 1);
        assert!(host.editor_state().chat.messages.is_empty());
    }
}

/// A field that leaves the screen lets go of the keyboard, so the next letter
/// is a tool shortcut again and not text in a hidden box.
#[test]
fn a_hidden_field_does_not_keep_the_keyboard() {
    for density in ChromeDensity::ALL {
        // The Components search, by the shortcut and by another tab.
        let mut host = host(density, false);
        assert!(host.apply_toggle_component_browser());
        settle(&mut host);
        assert!(host.apply_text('b'));
        assert!(host.apply_toggle_panel());
        assert!(!host.apply_text('v'), "{density:?}: the panel is shut");
        assert_eq!(host.editor_state().editor_ui.component_browser_search, "b");

        host.apply_toggle_component_browser();
        settle(&mut host);
        let card = layer_panel_rect(host.editor_state(), VH);
        let tabs = tab_row(host.editor_state(), card).expect("tab row");
        let layers = centre(tabs.rect_of(LeftPanelTab::Layers));
        click(&mut host, layers);
        assert!(!host.apply_text('v'), "{density:?}: another tab shows");
        assert_eq!(host.editor_state().editor_ui.component_browser_search, "b");

        // The panel's own close button.
        host.apply_toggle_component_browser();
        let close = panel_toggle_rect(host.editor_state());
        click(&mut host, centre(close));
        assert!(!host.apply_text('v'), "{density:?}: closed by its button");

        // A row being renamed is saved, as a click elsewhere saves it.
        for page in [false, true] {
            let mut host = self::host(density, true);
            if page {
                assert!(host.editor_state_mut().start_rename_page(1));
            } else {
                assert!(host.editor_state_mut().start_rename_layer(NodeId::new("a")));
            }
            assert!(host.apply_text('s'));
            assert!(host.apply_toggle_panel());
            assert!(!host.apply_text('v'), "{density:?}: page {page}");
            let doc = &host.editor_state().doc;
            let pages = doc.pages.as_ref().unwrap();
            let name = if page {
                pages[1].name.clone()
            } else {
                pages[0].children[0].base().name.clone().unwrap()
            };
            assert_eq!(name, if page { "Pricings" } else { "Headers" });
        }
    }
}

/// In a narrow window the open panel leaves the chat pill no room. The draft
/// waits for it; the keyboard does not.
#[test]
fn a_pill_without_room_keeps_its_draft_but_not_the_keyboard() {
    for density in ChromeDensity::ALL {
        for resize in [false, true] {
            let mut host = host(density, resize);
            let width = if resize { VW } else { 640.0 };
            (host.last_viewport_w, host.last_viewport_h) = (width, 600.0);
            assert!(host.ai_chat_rect(width, 600.0).is_some(), "a pill first");
            host.editor_state_mut().chat.focused = true;
            assert!(host.apply_text('h'));
            if resize {
                host.publish_viewport_geometry(640.0, 600.0);
            } else {
                assert!(host.apply_toggle_panel());
                settle(&mut host);
            }
            assert!(host.ai_chat_rect(640.0, 600.0).is_none());
            assert!(
                !host.editor_state().chat.focused,
                "{density:?}, resize {resize}"
            );
            assert!(!host.apply_text('v'));
            assert_eq!(host.editor_state().chat.input.text(), "h");
        }
    }
}
