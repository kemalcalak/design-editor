//! Tests for the editor-UI overlay state.
//!
//! Split out of the `editor_ui_state` spine (800-line file ceiling).

use super::*;
use crate::tool::Tool;

#[test]
fn default_editor_ui_is_quiescent() {
    let c = EditorUiState::new();
    assert!(!c.sidebar_open, "the canvas has the window until asked");
    assert_eq!(c.layer_panel_width, 288.0);
    assert_eq!(c.theme_mode, ThemeMode::Dark);
    assert_eq!(c.locale, Locale::EnUs);
    assert!(!c.file_menu_open);
    assert!(!c.export_dialog_open);
    assert!(!c.agent_settings_open);
    assert_eq!(c.tool_slots.shape, Tool::Rect);
    assert_eq!(c.property_tab, PropertyTab::Design);
    assert_eq!(c.flex_layout, FlexLayout::Free);
    assert!(c.recent_files.is_empty());
    assert!(c.collapsed_layers.is_empty());
}

#[test]
fn editor_pixel_scroll_fields_use_scroll_state() {
    let mut s = EditorUiState::default();

    s.property_panel_scroll.offset = 12.0;
    s.layer_pages_scroll.offset = 24.0;
    s.layer_layers_scroll.offset = 36.0;
    s.layer_pages_h_scroll.offset = 48.0;
    s.layer_layers_h_scroll.offset = 60.0;
    s.variables_scroll.offset = 72.0;
    s.design_md_panel.scroll.offset = 84.0;

    assert_eq!(s.property_panel_scroll.offset, 12.0);
    assert_eq!(s.layer_pages_scroll.offset, 24.0);
    assert_eq!(s.layer_layers_scroll.offset, 36.0);
    assert_eq!(s.layer_pages_h_scroll.offset, 48.0);
    assert_eq!(s.layer_layers_h_scroll.offset, 60.0);
    assert_eq!(s.variables_scroll.offset, 72.0);
    assert_eq!(s.design_md_panel.scroll.offset, 84.0);
}

#[test]
fn button_press_target_clears_chrome_button_families() {
    let mut ui = EditorUiState {
        pressed_button: Some(crate::button_press_state::ButtonPressTarget::FigmaImport(
            crate::FigmaImportButton::DropZone,
        )),
        ..Default::default()
    };

    assert!(
        ui.button_pressed(crate::button_press_state::ButtonPressTarget::FigmaImport(
            crate::FigmaImportButton::DropZone,
        ))
    );

    ui.clear_button_press_target();

    assert_eq!(ui.pressed_button, None);
}

#[test]
fn theme_mode_flips() {
    assert_eq!(ThemeMode::Dark.flipped(), ThemeMode::Light);
    assert_eq!(ThemeMode::Light.flipped(), ThemeMode::Dark);
}

#[test]
fn preview_mode_defaults_off() {
    let ui = EditorUiState::new();
    assert!(!ui.preview.mode);
    assert!(ui.preview.warnings.is_empty());
}

#[test]
fn preview_toggle_round_trips_and_clears_warnings() {
    let mut ui = EditorUiState::new();
    // Enter — flips on + clears stale warnings.
    ui.preview.warnings.push("stale".to_string());
    assert!(ui.toggle_preview());
    assert!(ui.preview.mode);
    assert!(ui.preview.warnings.is_empty());

    // A warning recorded during preview is dropped on exit.
    ui.preview
        .warnings
        .push("LegacyRolePromoted: button → text_input".to_string());
    assert!(!ui.toggle_preview());
    assert!(!ui.preview.mode);
    assert!(ui.preview.warnings.is_empty());
}

#[test]
fn preview_enter_exit_are_idempotent() {
    let mut ui = EditorUiState::new();
    ui.enter_preview();
    ui.enter_preview();
    assert!(ui.preview.mode);
    ui.exit_preview();
    ui.exit_preview();
    assert!(!ui.preview.mode);
}

#[test]
fn exit_preview_clears_device_state() {
    let mut c = EditorUiState::new();
    c.enter_preview();
    c.preview.device = Some(PreviewDeviceKind::Phone);
    c.preview.switcher_hover = Some(PreviewDeviceKind::Desktop);
    c.preview.switcher_pressed = Some(PreviewDeviceKind::Canvas);
    c.preview.screen_switcher_hover = Some(1);
    c.preview.screen_switcher_pressed = Some(2);
    c.exit_preview();
    assert_eq!(c.preview.device, None);
    assert_eq!(c.preview.switcher_hover, None);
    assert_eq!(c.preview.switcher_pressed, None);
    assert_eq!(c.preview.screen_switcher_hover, None);
    assert_eq!(c.preview.screen_switcher_pressed, None);
}

#[test]
fn export_format_metadata() {
    assert_eq!(ExportFormat::ALL.len(), 7);
    assert_eq!(ExportFormat::Png.extension(), "png");
    assert_eq!(ExportFormat::Jpeg.extension(), "jpg");
    assert_eq!(ExportFormat::Html.extension(), "html");
    assert_eq!(ExportFormat::HtmlTailwind.label(), "Tailwind");
    assert!(ExportFormat::HtmlTailwind.is_html() && !ExportFormat::Svg.is_html());
}

#[test]
fn builtin_agent_draft_ready_reads_focused_settings_input() {
    use crate::agent_settings::{BuiltinAgentField, SettingsFocus};

    let mut ui = EditorUiState::new();
    ui.agent_settings.begin_builtin_agent_draft();
    assert!(!ui.builtin_agent_draft_ready());

    ui.agent_settings.focus = Some(SettingsFocus::BuiltinAgentDraft(BuiltinAgentField::ApiKey));
    ui.settings_input.set_text("sk-test");

    assert!(ui.builtin_agent_draft_ready());

    ui.agent_settings.focus = None;
    let draft = ui
        .agent_settings
        .builtin_agent_draft
        .as_mut()
        .expect("draft exists");
    draft.api_key = "sk-test".into();
    draft.models.clear();
    assert!(ui.builtin_agent_draft_ready());
}

#[test]
fn acp_agent_draft_ready_reads_focused_settings_input() {
    use crate::agent_settings::{AcpAgentField, SettingsFocus};

    let mut ui = EditorUiState::new();
    ui.agent_settings.begin_acp_agent_draft();
    assert!(!ui.acp_agent_draft_ready());

    ui.agent_settings.focus = Some(SettingsFocus::AcpAgentDraft(AcpAgentField::Command));
    ui.settings_input.set_text("op-agent");

    assert!(ui.acp_agent_draft_ready());
}

#[test]
fn dirty_ready_repo_keeps_header_popovers_allowed() {
    // TS parity (the ready view now shows for dirty trees too): a
    // bound, non-merging repo shows the branch-picker / overflow
    // popovers whether the working tree is clean OR dirty. A periodic
    // status refresh must NOT force-close them just because files
    // changed — that was the pre-parity behaviour.
    let mut s = GitPanelState {
        in_repo: true,
        merging: false,
        ..Default::default()
    };
    assert!(s.header_popovers_allowed(), "clean bound repo");
    s.changed_files = vec![GitFileEntry {
        path: "a.de".into(),
        staged: false,
        status: 'M',
    }];
    assert!(
        s.header_popovers_allowed(),
        "dirty bound repo still shows the ready view → popovers stay"
    );
}

#[test]
fn non_ready_states_disallow_header_popovers() {
    // No repo, or a merge in progress → not the ready view → the
    // header popovers can't exist, so a refresh clears them.
    let mut s = GitPanelState {
        in_repo: false,
        ..Default::default()
    };
    assert!(!s.header_popovers_allowed(), "unbound repo");
    s.in_repo = true;
    s.merging = true;
    assert!(!s.header_popovers_allowed(), "merge in progress");
}

#[test]
fn tracked_picker_helpers_reset_select_interaction_state() {
    let mut s = GitPanelState {
        tracked_picker_selected: Some(2),
        ..Default::default()
    };
    s.tracked_picker.hover = Some(1);
    s.tracked_picker.pressed = Some(1);
    s.tracked_picker.scroll.offset = 44.0;

    s.open_tracked_picker();
    assert!(s.tracked_picker.open);
    assert_eq!(s.tracked_picker_selected, None);
    assert_eq!(s.tracked_picker.hover, None);
    assert_eq!(s.tracked_picker.pressed, None);
    assert_eq!(s.tracked_picker.scroll.offset, 0.0);

    s.tracked_picker_selected = Some(0);
    s.tracked_picker.hover = Some(0);
    s.tracked_picker.pressed = Some(0);
    s.tracked_picker.scroll.offset = 44.0;
    assert!(s.close_tracked_picker());
    assert!(!s.tracked_picker.open);
    assert_eq!(s.tracked_picker_selected, None);
    assert_eq!(s.tracked_picker.hover, None);
    assert_eq!(s.tracked_picker.pressed, None);
    assert_eq!(s.tracked_picker.scroll.offset, 0.0);
}

#[test]
fn font_picker_helpers_reset_select_interaction_state_and_search() {
    let mut ui = EditorUiState::new();
    ui.font_picker_search = "inter".to_string();
    ui.font_picker.hover = Some(1);
    ui.font_picker.pressed = Some(1);
    ui.font_picker.scroll.offset = 24.0;

    ui.toggle_font_picker();
    assert!(ui.font_picker.open);
    assert!(ui.font_picker_search.is_empty());
    assert_eq!(ui.font_picker.hover, None);
    assert_eq!(ui.font_picker.pressed, None);
    assert_eq!(ui.font_picker.scroll.offset, 0.0);

    ui.font_picker_search = "roboto".to_string();
    ui.font_picker.hover = Some(0);
    ui.font_picker.pressed = Some(0);
    ui.font_picker.scroll.offset = 24.0;
    assert!(ui.close_font_picker());
    assert!(!ui.font_picker.open);
    assert!(ui.font_picker_search.is_empty());
    assert_eq!(ui.font_picker.hover, None);
    assert_eq!(ui.font_picker.pressed, None);
    assert_eq!(ui.font_picker.scroll.offset, 0.0);
}

#[test]
fn chat_model_picker_helpers_reset_select_interaction_state_and_search() {
    let mut ui = EditorUiState::new();
    ui.chat_model_picker_input.set_text("gpt");
    ui.chat_model_picker.hover = Some(1);
    ui.chat_model_picker.pressed = Some(1);
    ui.chat_model_picker.scroll.offset = 28.0;

    assert!(ui.toggle_chat_model_picker());
    assert!(ui.chat_model_picker.open);
    assert!(ui.chat_model_picker_input.text().is_empty());
    assert_eq!(ui.chat_model_picker.hover, None);
    assert_eq!(ui.chat_model_picker.pressed, None);
    assert_eq!(ui.chat_model_picker.scroll.offset, 0.0);

    ui.chat_model_picker_input.set_text("claude");
    ui.chat_model_picker.hover = Some(0);
    ui.chat_model_picker.pressed = Some(0);
    ui.chat_model_picker.scroll.offset = 28.0;
    assert!(!ui.toggle_chat_model_picker());
    assert!(!ui.chat_model_picker.open);
    assert!(ui.chat_model_picker_input.text().is_empty());
    assert_eq!(ui.chat_model_picker.hover, None);
    assert_eq!(ui.chat_model_picker.pressed, None);
    assert_eq!(ui.chat_model_picker.scroll.offset, 0.0);
}

#[test]
fn cli_provider_state_shows_only_on_the_model_picker_or_agents_tab() {
    use crate::agent_settings::AgentSettingsTab;
    let mut ui = EditorUiState::new();
    assert!(!ui.shows_cli_provider_state(), "a fresh launch shows none");

    ui.toggle_chat_model_picker();
    assert!(ui.shows_cli_provider_state());
    ui.close_chat_model_picker();
    assert!(!ui.shows_cli_provider_state());

    ui.agent_settings.tab = AgentSettingsTab::Mcp;
    ui.agent_settings_open = true;
    assert!(
        !ui.shows_cli_provider_state(),
        "the MCP tab does not show provider connection state"
    );
    ui.agent_settings.tab = AgentSettingsTab::Agents;
    assert!(ui.shows_cli_provider_state());
    ui.agent_settings_open = false;
    assert!(
        !ui.shows_cli_provider_state(),
        "a remembered Agents tab behind a closed modal shows nothing"
    );
}

#[test]
fn icon_picker_helpers_reset_select_interaction_state_and_search() {
    let mut ui = EditorUiState::new();
    ui.icon_picker_replace_selection = true;
    ui.icon_picker_search = "home".to_string();
    ui.icon_picker_select_all = true;
    ui.icon_picker.hover = Some(1);
    ui.icon_picker.pressed = Some(1);

    ui.open_icon_picker(false);
    assert!(ui.icon_picker.open);
    assert!(!ui.icon_picker_replace_selection);
    assert!(ui.icon_picker_search.is_empty());
    assert!(!ui.icon_picker_select_all);
    assert_eq!(ui.icon_picker.hover, None);
    assert_eq!(ui.icon_picker.pressed, None);

    ui.icon_picker_replace_selection = true;
    ui.icon_picker_search = "settings".to_string();
    ui.icon_picker_select_all = true;
    ui.icon_picker.hover = Some(0);
    ui.icon_picker.pressed = Some(0);
    assert!(ui.close_icon_picker());
    assert!(!ui.icon_picker.open);
    assert!(!ui.icon_picker_replace_selection);
    assert!(ui.icon_picker_search.is_empty());
    assert!(!ui.icon_picker_select_all);
    assert_eq!(ui.icon_picker.hover, None);
    assert_eq!(ui.icon_picker.pressed, None);
}

#[test]
fn embed_host_parses_vscode_query() {
    assert_eq!(EmbedHost::from_query("?embed=vscode"), EmbedHost::VsCode);
    assert_eq!(EmbedHost::from_query("embed=vscode"), EmbedHost::VsCode);
    assert_eq!(
        EmbedHost::from_query("?foo=1&embed=vscode"),
        EmbedHost::VsCode
    );
}

#[test]
fn embed_host_defaults_to_none_for_unknown_or_absent() {
    assert_eq!(EmbedHost::from_query(""), EmbedHost::None);
    assert_eq!(EmbedHost::from_query("?embed=web"), EmbedHost::None);
    assert_eq!(EmbedHost::from_query("?embedded=vscode"), EmbedHost::None);
    assert_eq!(EditorUiState::default().embed, EmbedHost::None);
}

#[test]
fn host_theme_override_changes_only_the_effective_theme() {
    let mut ui = EditorUiState {
        theme_mode: ThemeMode::Dark,
        ..EditorUiState::default()
    };
    assert_eq!(ui.effective_theme_mode(), ThemeMode::Dark);

    ui.set_host_theme_override(Some(ThemeMode::Light));
    assert_eq!(ui.effective_theme_mode(), ThemeMode::Light);
    assert_eq!(ui.theme_mode, ThemeMode::Dark);

    ui.set_host_theme_override(None);
    assert_eq!(ui.effective_theme_mode(), ThemeMode::Dark);
}

#[test]
fn host_locale_override_changes_only_the_effective_locale() {
    let mut ui = EditorUiState {
        locale: Locale::ZhCn,
        ..EditorUiState::default()
    };
    assert_eq!(ui.effective_locale(), Locale::ZhCn);

    ui.set_host_locale_override(Some(Locale::EnUs));
    assert_eq!(ui.effective_locale(), Locale::EnUs);
    assert_eq!(ui.locale, Locale::ZhCn);

    ui.set_host_locale_override(None);
    assert_eq!(ui.effective_locale(), Locale::ZhCn);
}

fn recents(paths: &[&str]) -> Vec<RecentFile> {
    paths
        .iter()
        .enumerate()
        .map(|(i, path)| RecentFile {
            path: (*path).to_string(),
            modified_at: i as u64,
        })
        .collect()
}

fn recent_paths(ui: &EditorUiState) -> Vec<&str> {
    ui.recent_files.iter().map(|r| r.path.as_str()).collect()
}

#[test]
fn reconcile_recent_files_moves_op_to_its_de_sibling_and_keeps_the_rest() {
    let on_disk = ["/d/a.de", "/d/b.de", "/d/c.pen", "/d/old.op"];
    let mut ui = EditorUiState {
        recent_files: recents(&[
            "/d/a.de",
            "/d/gone.de",
            "/d/b.op",
            "/d/old.op",
            "/d/c.pen",
            "/tmp/scratch/pricing.op",
        ]),
        ..Default::default()
    };

    let changed = ui.reconcile_recent_files(|p| on_disk.contains(&p.to_string_lossy().as_ref()));

    assert!(changed);
    // `b.op` follows its existing `.de` sibling; `old.op` has none and stays
    // as it is, and `gone.de` and the scratch `.op` are kept too (#487).
    assert_eq!(
        recent_paths(&ui),
        [
            "/d/a.de",
            "/d/gone.de",
            "/d/b.de",
            "/d/old.op",
            "/d/c.pen",
            "/tmp/scratch/pricing.op"
        ]
    );
    assert_eq!(ui.recent_files[2].modified_at, 2);
}

#[test]
fn reconcile_recent_files_with_every_path_missing_keeps_the_list() {
    let mut ui = EditorUiState {
        recent_files: recents(&["/tmp/a.de", "/gone/b.de", "/gone/c.pen"]),
        ..Default::default()
    };

    assert!(!ui.reconcile_recent_files(|_| false));

    assert_eq!(
        recent_paths(&ui),
        ["/tmp/a.de", "/gone/b.de", "/gone/c.pen"]
    );
}

#[test]
fn missing_recent_files_are_hidden_and_return_with_the_file() {
    let mut ui = EditorUiState {
        recent_files: recents(&["/d/a.de", "/d/b.de", "/d/c.de"]),
        ..Default::default()
    };
    let missing = |paths: &[&str]| paths.iter().map(|p| p.to_string()).collect();

    assert!(ui.set_missing_recent(missing(&["/d/b.de", "/not/listed.de"])));
    // Only listed entries count; the stored list is untouched.
    assert_eq!(ui.missing_recent.len(), 1);
    assert_eq!(ui.recent_files.len(), 3);
    let visible: Vec<&str> = ui
        .visible_recent_files()
        .iter()
        .map(|r| r.path.as_str())
        .collect();
    assert_eq!(visible, ["/d/a.de", "/d/c.de"]);
    // Indices count visible entries.
    assert_eq!(
        ui.visible_recent_at(1).map(|r| r.path.as_str()),
        Some("/d/c.de")
    );
    assert!(ui.visible_recent_at(2).is_none());
    assert!(!ui.set_missing_recent(missing(&["/d/b.de"])));

    // The file is back.
    assert!(ui.set_missing_recent(missing(&[])));
    assert_eq!(ui.visible_recent_files().len(), 3);

    // Touching an entry (open, save) shows it at once.
    ui.mark_recent_missing("/d/a.de");
    ui.touch_recent_file("/d/a.de".into(), 9);
    assert!(ui.missing_recent.is_empty());
}

#[test]
fn recent_list_keeps_two_hundred_and_drops_the_oldest_past_that() {
    assert_eq!(RECENT_FILE_CAP, 200);
    let mut ui = EditorUiState::default();
    for i in 0..RECENT_FILE_CAP + 5 {
        ui.touch_recent_file(format!("/d/{i}.de"), i as u64);
    }
    assert_eq!(ui.recent_files.len(), RECENT_FILE_CAP);
    assert_eq!(
        ui.recent_files[0].path,
        format!("/d/{}.de", RECENT_FILE_CAP + 4)
    );
    assert_eq!(ui.recent_files[RECENT_FILE_CAP - 1].path, "/d/5.de");
}

#[test]
fn reconcile_recent_files_keeps_the_newest_of_duplicates() {
    let mut ui = EditorUiState {
        recent_files: recents(&["/d/x.op", "/d/y.de", "/d/x.de"]),
        ..Default::default()
    };

    assert!(ui.reconcile_recent_files(|_| true));

    assert_eq!(recent_paths(&ui), ["/d/x.de", "/d/y.de"]);
    assert_eq!(ui.recent_files[0].modified_at, 0);
}

#[test]
fn reconcile_recent_files_reports_no_change_when_all_open() {
    let mut ui = EditorUiState {
        recent_files: recents(&["/d/a.de", "/d/b.pen"]),
        ..Default::default()
    };

    assert!(!ui.reconcile_recent_files(|_| true));
    assert_eq!(recent_paths(&ui), ["/d/a.de", "/d/b.pen"]);
}

#[test]
fn recent_paging_math_covers_empty_exact_and_partial_pages() {
    use super::home::{clamp_recent_page, recent_page_count, recent_page_range, HOME_RECENT_MAX};
    let n = HOME_RECENT_MAX;
    assert_eq!(recent_page_count(0), 1);
    assert_eq!(recent_page_count(n), 1);
    assert_eq!(recent_page_count(n + 1), 2);
    assert_eq!(recent_page_count(3 * n), 3);
    assert_eq!(recent_page_range(0, 0), 0..0);
    assert_eq!(recent_page_range(0, 3), 0..3);
    assert_eq!(recent_page_range(1, n + 3), n..n + 3);
    // A page past the end (files went missing) falls back to the last one.
    assert_eq!(clamp_recent_page(9, n + 3), 1);
    assert_eq!(recent_page_range(9, n + 3), n..n + 3);
    assert_eq!(recent_page_range(2, 2 * n), n..2 * n);
}

#[test]
fn recent_pager_steps_and_stops_at_both_ends() {
    use super::home::{HomeState, HOME_RECENT_MAX};
    let total = 2 * HOME_RECENT_MAX + 1;
    let mut home = HomeState::default();
    assert!(!home.step_recent_page(-1, total));
    assert!(home.step_recent_page(1, total));
    assert!(home.step_recent_page(1, total));
    assert_eq!(home.recent_page, 2);
    assert!(!home.step_recent_page(1, total));
    assert!(home.step_recent_page(-1, total));
    assert_eq!(home.recent_page, 1);
    // Files vanished: the stale page is pulled back before stepping.
    assert!(home.step_recent_page(-1, 3));
    assert_eq!(home.recent_page, 0);
}
