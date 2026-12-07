//! Native-menu action dispatch for [`DesktopApp`].
//!
//! Split out of the runner spine (`main.rs`) to keep that file under the
//! 800-line cap. Behaviour is unchanged — these are the same host calls
//! the keyboard shortcuts make.

use winit::event_loop::ActiveEventLoop;
use winit::window::Fullscreen;

use crate::{menu, persistence, update_check, DesktopApp};

/// File-menu label for a recent path — the file name, falling back to the
/// full path when it has no final component.
fn recent_menu_label(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| path.to_string())
}

impl DesktopApp {
    /// Sync the native File ▸ Open Recent submenu with the host's current
    /// recent-file list (file names, newest first). Cheap to call every loop
    /// iteration: the muda submenu is rebuilt only when the labels actually
    /// changed, so it stays current no matter which path (native menu,
    /// in-canvas File menu, or Finder open) touched the recent list. No-op
    /// off macOS.
    pub(crate) fn refresh_recent_menu(&mut self) {
        // Menu-item labels are baked at build time, so a locale switch
        // needs a full rebuild (replaces the NSApp main menu). Cheap
        // equality check per loop iteration; rebuilds only on change.
        let locale = self.host.editor_state().editor_ui.locale;
        if let (Some(menu), Some(window)) = (self.app_menu.as_ref(), self.window.as_ref()) {
            if menu.locale() != locale {
                self.app_menu = Some(menu::AppMenu::install_with_locale(window, locale));
                // Force a reseed of the fresh menu's recent submenu below.
                self.recent_menu_paths.clear();
                self.recent_menu_labels.clear();
            }
        }
        let Some(menu) = self.app_menu.as_ref() else {
            return;
        };
        let recent = || {
            self.host
                .editor_state()
                .editor_ui
                .visible_recent()
                .take(de_editor_core::editor_ui_state::MENU_RECENT_MAX)
        };
        // Allocation-free change check first (an iterator comparison): this
        // runs on EVERY loop iteration, and building the label strings each
        // time (path parsing + per-entry allocations) showed up in
        // gesture-time profiles. Labels are derived only when the paths
        // changed.
        if recent()
            .map(|r| r.path.as_str())
            .eq(self.recent_menu_paths.iter().map(String::as_str))
        {
            return;
        }
        let labels: Vec<String> = recent().map(|r| recent_menu_label(&r.path)).collect();
        let paths: Vec<String> = recent().map(|r| r.path.clone()).collect();
        self.recent_menu_paths = paths;
        if labels != self.recent_menu_labels {
            menu.set_recent_files(&labels);
            self.recent_menu_labels = labels;
        }
    }

    /// Open one recent file by its path. `true` when a document opened.
    pub(crate) fn open_recent_path(&mut self, path: String) -> bool {
        let opened = persistence::run_action(
            de_editor_core::editor_ui_state::FileAction::OpenRecent(path),
            &mut self.host,
            &mut self.current_path,
            self.window.as_ref(),
        ) == de_host_services::doc_io::ActionOutcome::Saved;
        if opened {
            self.mark_document_saved();
        }
        opened
    }

    /// Dispatch a native-menu selection onto the matching host action —
    /// the same calls the keyboard shortcuts make.
    pub(crate) fn handle_menu_action(
        &mut self,
        action: menu::MenuAction,
        event_loop: &ActiveEventLoop,
    ) {
        let consumed = if action == menu::MenuAction::Quit {
            // Route through the unsaved-changes prompt — Cancel
            // there aborts the quit.
            if self.confirm_close() {
                event_loop.exit();
            }
            false
        } else {
            self.apply_menu_action(action)
        };
        if consumed {
            self.request_redraw(true);
        }
    }

    /// Every menu action but Quit (which needs the event loop); also the
    /// command palette's runner-side commands (#395). `true` when a
    /// repaint is owed.
    pub(crate) fn apply_menu_action(&mut self, action: menu::MenuAction) -> bool {
        use menu::MenuAction as A;
        match action {
            A::Home => {
                let outcome = persistence::run_action(
                    de_editor_core::editor_ui_state::FileAction::Home,
                    &mut self.host,
                    &mut self.current_path,
                    self.window.as_ref(),
                );
                outcome == de_host_services::doc_io::ActionOutcome::Noop
            }
            A::New => {
                if persistence::run_action(
                    de_editor_core::editor_ui_state::FileAction::New,
                    &mut self.host,
                    &mut self.current_path,
                    self.window.as_ref(),
                ) == de_host_services::doc_io::ActionOutcome::Saved
                {
                    self.mark_document_saved();
                }
                true
            }
            A::Open => {
                let ok = persistence::handle_open(
                    &mut self.host,
                    &mut self.current_path,
                    self.window.as_ref(),
                );
                if ok {
                    self.mark_document_saved();
                }
                ok
            }
            // The submenu was built from `recent_menu_paths`, so the index
            // names the entry the user saw even if the list moved since.
            A::OpenRecent(i) => match self.recent_menu_paths.get(i).cloned() {
                Some(path) => self.open_recent_path(path),
                None => false,
            },
            A::Save => {
                self.host.commit_variable_row_focus_if_any_pub();
                self.request_background_save()
            }
            A::SaveAs => {
                self.host.commit_variable_row_focus_if_any_pub();
                self.request_background_save_as()
            }
            A::SaveAsTemplate => self.save_current_as_template(),
            A::Export => {
                self.host.commit_variable_row_focus_if_any_pub();
                self.host
                    .editor_state_mut()
                    .editor_ui
                    .image_panel
                    .close_popovers();
                persistence::run_action(
                    de_editor_core::editor_ui_state::FileAction::ExportImage,
                    &mut self.host,
                    &mut self.current_path,
                    self.window.as_ref(),
                );
                true
            }
            A::Undo => self.host.apply_undo(),
            A::Redo => self.host.apply_redo(),
            // Route through the input-aware dispatch (not the raw
            // `host.apply_*`) so Cmd+X / C / V cut, copy, and paste work
            // inside focused text fields. On macOS / Windows the Edit-menu
            // accelerator owns these chords (AppKit / Win32 consume the key
            // event, so the winit keydown in `handle_key_pressed` never
            // fires) — the same single-path-per-platform contract the
            // existing Undo / Duplicate menu items rely on, which would
            // otherwise double-fire on every press. Linux has no native
            // menu, so there `handle_key_pressed` is the only path.
            A::Cut => self.handle_cmd_cut(),
            A::Copy => self.handle_cmd_copy(),
            A::Paste => self.handle_cmd_paste(),
            A::SelectAll => self.host.apply_select_all(),
            A::Duplicate => self.host.apply_duplicate(),
            A::Group => self.host.apply_group(),
            A::Ungroup => self.host.apply_ungroup(),
            A::RenameLayers => self.host.apply_open_rename_layers(),
            A::PathOp(op) => self.host.apply_path_operation(op.operation()),
            A::ToggleFullscreen => {
                if let Some(window) = self.window.as_ref() {
                    let next = match window.fullscreen() {
                        Some(_) => None,
                        None => Some(Fullscreen::Borderless(None)),
                    };
                    window.set_fullscreen(next);
                }
                false
            }
            // Same call as the Cmd/Ctrl+Enter key arm; Home has no page.
            A::TogglePixelGridSnap => self.host.apply_toggle_pixel_grid_snap(),
            A::TogglePixelGrid => self.host.apply_toggle_pixel_grid(),
            A::CopyAs(format) => self.copy_selection_as(format),
            A::Present => {
                !self.host.home_visible() && self.host.toggle_present_with_cached_viewport()
            }
            A::TogglePrototypeLinks => {
                let prototype = &mut self.host.editor_state_mut().editor_ui.prototype;
                prototype.show_links = !prototype.show_links;
                self.host.mark_editor_state_dirty();
                true
            }
            A::ToggleGitPanel => {
                let opening = !self.host.editor_state().editor_ui.git_panel.open;
                if opening {
                    self.host
                        .editor_state_mut()
                        .editor_ui
                        .image_panel
                        .close_popovers();
                    // Show "Loading…" until the first snapshot lands,
                    // then request the snapshot from the git session.
                    self.host.editor_state_mut().editor_ui.git_panel.loading = true;
                    self.refresh_git_panel();
                } else {
                    // Closing — release the commit input's focus and
                    // discard any open diff view so a later reopen
                    // starts clean on the status list. Drop the diff
                    // job too: a result landing post-close must not
                    // repopulate the now-hidden panel.
                    self.git_diff_job = None;
                    // Abandon an in-flight clone + close its wizard so a
                    // result can't bind onto a hidden panel and a rapid
                    // close→reopen can't resurface a stale cloning form.
                    self.git_clone_job = None;
                    let panel = &mut self.host.editor_state_mut().editor_ui.git_panel;
                    panel.defocus_commit_input(0);
                    panel.remote_focused = false;
                    panel.https_focused = false;
                    panel.diff = None;
                    panel.merge_resolve = None;
                    panel.clone_form = None;
                }
                self.host.editor_state_mut().editor_ui.git_panel.open = opening;
                self.host.mark_editor_state_dirty();
                true
            }
            A::ToggleDesignMdPanel => {
                let ui = &mut self.host.editor_state_mut().editor_ui;
                let opening = !ui.design_md_panel.open;
                if opening {
                    ui.image_panel.close_popovers();
                    // Centre the floating panel on the viewport the
                    // first time it opens (and re-centre on reopen so
                    // it never strands off-screen after a resize).
                    ui.design_md_panel.pos = Some((
                        ((self.viewport_width - de_editor_ui::widgets::DESIGN_MD_PANEL_W) / 2.0)
                            .max(0.0),
                        ((self.viewport_height - de_editor_ui::widgets::DESIGN_MD_PANEL_H) / 2.0)
                            .max(0.0),
                    ));
                }
                ui.design_md_panel.open = opening;
                self.host.mark_editor_state_dirty();
                true
            }
            A::ToggleComponentBrowserPanel => {
                // The browser lives in the rail's Components tab (#30): the
                // menu item takes the user there with the search focused.
                let ui = &mut self.host.editor_state_mut().editor_ui;
                ui.image_panel.close_popovers();
                ui.open_components_tab();
                self.host.mark_editor_state_dirty();
                true
            }
            A::Quit => false,
            A::CommandPalette => self.host.apply_toggle_command_palette(
                de_editor_core::command_palette::PaletteMode::Commands,
            ),
            A::FindLayers => self.host.apply_toggle_command_palette(
                de_editor_core::command_palette::PaletteMode::FindLayers,
            ),
            A::CheckUpdates => {
                // Make every manual check visible immediately. An automatic
                // startup probe may already be running, so reveal that same
                // worker instead of stacking another request.
                self.host.apply_open_agent_settings_tab(
                    de_editor_core::agent_settings::AgentSettingsTab::System,
                );
                self.host.editor_state_mut().editor_ui.update_status =
                    de_editor_core::UpdateStatus::Checking;
                self.host.mark_editor_state_dirty();
                self.start_update_check();
                true
            }
            A::OpenGithub => {
                update_check::open_url("https://github.com/kemalcalak/design-editor");
                false
            }
        }
    }
}
