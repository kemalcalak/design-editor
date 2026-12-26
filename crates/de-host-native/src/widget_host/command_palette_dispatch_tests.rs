use super::*;
use de_editor_core::NodeId;

fn host() -> WidgetHostNative {
    let doc = serde_json::json!({"version": "1.0.0", "pages": [
        {"id": "p1", "name": "Home", "children": [
            {"type": "frame", "id": "board", "name": "Board", "width": 400, "height": 300,
             "children": [{"type": "text", "id": "title", "name": "Title", "content": "Welcome"}]}
        ]},
        {"id": "p2", "name": "Checkout", "children": [
            {"type": "frame", "id": "pay", "name": "Pay board", "x": 2000, "y": 2000,
             "width": 400, "height": 300,
             "children": [{"type": "text", "id": "cta", "name": "Pay now", "content": "Pay now"}]}
        ]}
    ]});
    let mut host = WidgetHostNative::new();
    *host.editor_state_mut() = de_editor_core::EditorState::from_document(
        jian_ops_schema::load_str(&doc.to_string())
            .expect("fixture")
            .value,
    );
    host.editor_state_mut().editor_ui.home.hide();
    host.mark_editor_state_dirty();
    host
}

fn type_text(host: &mut WidgetHostNative, text: &str) {
    for c in text.chars() {
        assert!(host.apply_text(c));
    }
}

#[test]
fn the_palette_is_modal_over_keys_presses_and_document_chords() {
    let mut host = host();
    assert!(host.apply_toggle_command_palette(PaletteMode::Commands));
    assert!(host.input_active_pub(), "letters must not switch tools");
    assert!(host.non_chat_input_owns_keyboard_pub());
    host.editor_state_mut()
        .set_single_selection(NodeId::new("board"));
    assert!(!host.apply_group());
    assert!(!host.apply_undo());
    assert!(!host.apply_open_rename_layers());
    assert!(!host.toggle_preview_with_cached_viewport());
    assert!(host.dispatch_command_palette_press(600.0, 790.0, 1200.0, 800.0));
    assert!(!host.command_palette_open(), "the scrim closes it");
}

#[test]
fn find_enter_switches_page_selects_and_frames() {
    let mut host = host();
    host.last_viewport_w = 1200.0;
    host.last_viewport_h = 800.0;
    assert!(host.apply_toggle_command_palette(PaletteMode::FindLayers));
    type_text(&mut host, "pay now");
    let before = host.editor_state().viewport;
    assert!(host.apply_send());
    assert!(!host.command_palette_open());
    assert_eq!(host.editor_state().ui.active_page_index, 1);
    assert_eq!(host.editor_state().selection.anchor.as_str(), "cta");
    assert_ne!(host.editor_state().viewport, before, "the match is framed");
}

#[test]
fn shift_enter_selects_every_match_and_escape_closes() {
    let mut host = host();
    host.last_viewport_w = 1200.0;
    host.last_viewport_h = 800.0;
    assert!(host.apply_toggle_command_palette(PaletteMode::FindLayers));
    type_text(&mut host, "type:frame");
    assert!(host.palette_activate(true));
    assert_eq!(host.editor_state().selection.set.len(), 1);
    assert!(host.apply_toggle_command_palette(PaletteMode::FindLayers));
    assert!(host.apply_escape());
    assert!(!host.command_palette_open());
}

#[test]
fn commands_run_through_their_shortcut_paths() {
    let mut host = host();
    assert!(host.apply_toggle_command_palette(PaletteMode::Commands));
    type_text(&mut host, "rectangle tool");
    assert!(host.apply_send());
    assert_eq!(host.editor_state().tool, de_editor_core::Tool::Rect);
    // A file command is handed to the runner.
    assert!(host.apply_toggle_command_palette(PaletteMode::Commands));
    type_text(&mut host, "save as");
    assert!(host.apply_send());
    assert_eq!(
        host.take_palette_runner_request(),
        Some(PaletteRunnerRequest::Command(PaletteCommand::SaveAs))
    );
    assert_eq!(host.take_palette_runner_request(), None);
}

#[test]
fn backspace_and_paste_refresh_the_results() {
    let mut host = host();
    assert!(host.apply_toggle_command_palette(PaletteMode::FindLayers));
    assert!(host.apply_input_paste("welc"));
    let rows = |host: &WidgetHostNative| {
        host.editor_state()
            .editor_ui
            .command_palette
            .as_ref()
            .unwrap()
            .rows
            .len()
    };
    assert_eq!(rows(&host), 1);
    for _ in 0..4 {
        assert!(host.apply_backspace());
    }
    assert_eq!(rows(&host), 0, "an empty query lists nothing");
}

#[test]
fn a_replace_survives_an_inline_edit_that_was_open() {
    let mut host = host();
    assert!(host
        .editor_state_mut()
        .start_text_edit(NodeId::new("title")));
    host.mark_editor_state_dirty();
    assert!(host.apply_toggle_command_palette(PaletteMode::FindLayers));
    type_text(&mut host, "welcome");
    assert!(host.palette_tab());
    type_text(&mut host, "Hello");
    assert!(host.apply_send(), "Enter in the replace field");
    assert!(host.apply_escape());
    // The next keys must not write the old edit's draft back.
    host.apply_text('x');
    let content = |host: &WidgetHostNative| {
        let node = de_editor_core::walkers::find_node(
            host.editor_state().active_children(),
            &NodeId::new("title"),
        )
        .unwrap();
        de_editor_core::find_layers::node_text_content(node).unwrap()
    };
    assert_eq!(content(&host), "Hello");
    assert!(host.editor_state().ui.text_editing.is_none());
}

#[test]
fn cmd_a_from_the_menu_selects_the_palette_field() {
    let mut host = host();
    assert!(host.apply_toggle_command_palette(PaletteMode::Commands));
    type_text(&mut host, "undo");
    host.editor_state_mut()
        .set_single_selection(NodeId::new("board"));
    assert!(host.apply_select_all());
    let palette = host
        .editor_state()
        .editor_ui
        .command_palette
        .as_ref()
        .unwrap();
    assert!(palette.input.is_select_all());
    assert_eq!(
        host.editor_state().selection.set.len(),
        1,
        "canvas untouched"
    );
}

fn at_size(density: de_editor_core::chrome_metrics::ChromeDensity) -> WidgetHostNative {
    let mut host = host();
    host.last_viewport_w = 1200.0;
    host.last_viewport_h = 800.0;
    host.editor_state_mut()
        .editor_ui
        .set_chrome_density(density);
    host
}

/// The centre of the row for `command`, scrolled into view.
fn row_of(host: &mut WidgetHostNative, wanted: &str) -> Point2D {
    for _ in 0..100 {
        let ui = &host.editor_state().editor_ui;
        let palette = ui.command_palette.as_ref().unwrap();
        if palette.rows[palette.highlighted].label == wanted {
            let index = palette.highlighted;
            let panel = CommandPalettePanel::for_editor(host.editor_state()).unwrap();
            let row = panel.row_rect(panel.rect(1200.0, 800.0), index);
            return Point2D::new(row.origin.x + 60.0, row.origin.y + row.size.y / 2.0);
        }
        host.palette_move(1);
    }
    panic!("no row {wanted}");
}

/// A press on a row runs it: the same commands as before, and the ones the
/// drawing adds (#402).
#[test]
fn a_pressed_row_runs_its_command_at_both_densities() {
    use de_editor_core::Tool;
    for density in de_editor_core::chrome_metrics::ChromeDensity::ALL {
        let mut host = at_size(density);
        for (label, tool) in [("Star", Tool::Star), ("Browser", Tool::Browser)] {
            host.apply_toggle_command_palette(PaletteMode::Commands);
            let at = row_of(&mut host, label);
            host.apply_cursor_move(at.x, at.y);
            assert!(host.apply_press(at.x, at.y, 1200.0, 800.0));
            host.apply_release();
            assert!(!host.command_palette_open(), "{density:?} {label}");
            assert_eq!(host.editor_state().tool, tool);
        }
        host.apply_toggle_command_palette(PaletteMode::Commands);
        let at = row_of(&mut host, "Import Image or SVG\u{2026}");
        assert!(host.apply_press(at.x, at.y, 1200.0, 800.0));
        assert!(host.editor_state().editor_ui.pending_file_action.is_some());
    }
}

#[test]
fn two_masters_can_be_combined_from_the_palette() {
    let mut host = at_size(Default::default());
    let doc = serde_json::json!({"version": "1.0.0", "children": [
        {"type": "frame", "id": "a", "name": "Button, small", "width": 80, "height": 30, "reusable": true, "children": []},
        {"type": "frame", "id": "b", "name": "Button, large", "x": 200, "width": 120, "height": 40, "reusable": true, "children": []}
    ]});
    *host.editor_state_mut() = de_editor_core::EditorState::from_document(
        jian_ops_schema::load_str(&doc.to_string()).unwrap().value,
    );
    host.editor_state_mut().editor_ui.home.hide();
    let listed = |host: &mut WidgetHostNative| {
        host.apply_toggle_command_palette(PaletteMode::Commands);
        type_text(host, "variants");
        let ui = &host.editor_state().editor_ui;
        let rows = &ui.command_palette.as_ref().unwrap().rows;
        rows.iter().any(|row| row.label == "Combine as variants")
    };
    assert!(!listed(&mut host), "nothing to combine yet");
    host.apply_escape();
    host.apply_select_all();
    assert!(listed(&mut host));
    assert!(host.apply_send());
    let page = host.editor_state().active_children();
    assert_eq!(page.len(), 1, "one set holds both");
}

/// The request lands in the composer, unsent; a draft keeps its own chat.
#[test]
fn a_request_goes_to_the_agents_composer() {
    let mut host = at_size(Default::default());
    host.apply_toggle_command_palette(PaletteMode::Commands);
    type_text(&mut host, "add a price table");
    assert!(host.palette_ask_agent());
    assert!(!host.command_palette_open());
    let chat = &host.editor_state().chat;
    assert_eq!(chat.input.text(), "add a price table");
    assert!(chat.focused && chat.messages.is_empty());
    host.apply_text('s');
    assert_eq!(host.editor_state().chat.input.text(), "add a price tables");

    let tabs = host.editor_state().chat.tabs().len();
    host.apply_toggle_command_palette(PaletteMode::Commands);
    type_text(&mut host, "zzqx");
    let at = row_of(&mut host, "\u{201c}zzqx\u{201d}");
    assert!(host.apply_press(at.x, at.y, 1200.0, 800.0));
    let chat = &host.editor_state().chat;
    assert_eq!(chat.input.text(), "zzqx");
    assert_eq!(chat.tabs().len(), tabs + 1);
}

/// No room for the composer over the canvas: the Agent tab takes the text.
#[test]
fn a_request_is_never_typed_out_of_sight() {
    let mut host = at_size(Default::default());
    host.last_viewport_w = 300.0;
    host.apply_toggle_command_palette(PaletteMode::Commands);
    type_text(&mut host, "zzqx");
    assert!(host.palette_ask_agent());
    assert!(
        host.ai_chat_rect(300.0, 800.0).is_some() || host.editor_state().editor_ui.sidebar_open
    );
}

/// Whatever held the keyboard, the letters after Cmd+J or a request handed
/// over from the palette go to the composer.
#[test]
fn every_field_lets_go_when_the_chat_takes_the_keyboard() {
    type Open = fn(&mut WidgetHostNative);
    let fields: [(&str, Open); 9] = [
        ("git commit", |h| {
            h.editor_state.editor_ui.git_panel.commit_focused = true
        }),
        ("git remote", |h| {
            h.editor_state.editor_ui.git_panel.remote_focused = true
        }),
        ("variables search", |h| {
            h.editor_state.editor_ui.variables_panel_open = true;
            h.editor_state.editor_ui.variables_search_focus = true;
        }),
        ("layer rename", |h| {
            assert!(h.editor_state.start_rename_layer(NodeId::new("board")));
        }),
        ("font picker", |h| {
            h.editor_state.editor_ui.font_picker.open = true
        }),
        ("icon picker", |h| {
            h.editor_state.editor_ui.open_icon_picker(false)
        }),
        ("model picker", |h| {
            assert!(h.editor_state.editor_ui.toggle_chat_model_picker());
        }),
        ("canvas text", |h| {
            assert!(h.editor_state.start_text_edit(NodeId::new("title")));
        }),
        ("component search", |h| {
            h.editor_state.editor_ui.component_browser_search_focused = true
        }),
    ];
    for (name, open) in fields {
        for from_palette in [false, true] {
            let mut host = at_size(Default::default());
            open(&mut host);
            if from_palette {
                host.apply_toggle_command_palette(PaletteMode::Commands);
                type_text(&mut host, "hi");
                assert!(host.palette_ask_agent());
            } else {
                assert!(host.apply_toggle_chat());
                type_text(&mut host, "hi");
            }
            assert!(host.apply_text('z'), "{name}");
            assert_eq!(host.editor_state().chat.input.text(), "hiz", "{name}");
        }
    }
}
