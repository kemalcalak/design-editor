//! Desktop-app glue for the live MCP server and terminal integrations.

#[path = "agent_mcp_host.rs"]
pub(crate) mod agent_mcp_host;

use super::{mcp_integrations, DesktopApp};

fn mark_external_document_replacement_dirty(state: &mut de_editor_core::EditorState) {
    // `replace_document` intentionally resets to a clean revision for Open.
    // A live MCP replacement is an external edit, not a disk load, so mint a
    // revision before the desktop's close/reload guards inspect it.
    state.mark_document_changed();
}

impl DesktopApp {
    pub(crate) fn bootstrap_mcp_runtime_from_settings(&mut self) -> bool {
        let detected_flags = match &self.mcp_integrations_home {
            Some(home) => mcp_integrations::detect_enabled_clis_at_home(home),
            None => mcp_integrations::detect_enabled_clis(),
        };
        let settings = &mut self.host.editor_state_mut().editor_ui.agent_settings;
        let mut changed = false;
        // Native CLI config is the source of truth at launch. In particular,
        // do not let a persisted Design Editor toggle silently overwrite an
        // explicit `enabled = false` (or equivalent) written by the CLI.
        if settings.mcp_cli_enabled != detected_flags {
            settings.mcp_cli_enabled = detected_flags;
            changed = true;
        }
        let any_cli_enabled = settings.mcp_cli_enabled.iter().any(|enabled| *enabled);
        let port = settings.mcp_server.port;
        if any_cli_enabled && !settings.mcp_server.running {
            settings.mcp_server.running = true;
            changed = true;
        }
        if changed {
            self.host.mark_editor_state_dirty();
        }
        changed |= self.reconcile_mcp_server_from_settings();
        changed |= self.reconcile_agent_mcp();
        if any_cli_enabled {
            changed |= self.reconcile_mcp_cli_integrations(Some(([false; 13], port)));
        }
        if self.mcp_server_active() {
            changed |= self.request_redraw(false);
        }
        changed
    }

    /// Reconcile the live MCP server against settings + the `--live-mcp`
    /// force flag. Returns `true` when the server's running-state or port
    /// changed (so the caller refreshes the discovery file). A forced
    /// (`de start`) launch starts the server WITHOUT mutating or persisting
    /// the user's settings — the runtime force port is updated to the bound
    /// port instead, so a one-off `de start` never rewrites saved prefs.
    pub(crate) fn reconcile_mcp_server_from_settings(&mut self) -> bool {
        let setting_running = self
            .host
            .editor_state()
            .editor_ui
            .agent_settings
            .mcp_server
            .running;
        let setting_port = self
            .host
            .editor_state()
            .editor_ui
            .agent_settings
            .mcp_server
            .port;
        let forced = self.force_live_mcp_port.is_some();
        let desired = setting_running || forced;
        let port = self.force_live_mcp_port.unwrap_or(setting_port);

        if !desired {
            // Report the change so the caller removes the stale port file.
            if let Some(mut server) = self.mcp_server.take() {
                server.stop();
                return true;
            }
            return false;
        }
        if self
            .mcp_server
            .as_ref()
            .is_some_and(|server| server.port() == port)
        {
            return false;
        }
        if let Some(mut server) = self.mcp_server.take() {
            server.stop();
        }
        match de_host_services::mcp_live::McpLiveServer::start_with_wake(
            port,
            self.mcp_wake_callback(),
        ) {
            Ok(mut server) => {
                server.note_editor(self.host.editor_state());
                let bound_port = server.port();
                self.mcp_server = Some(server);
                self.note_bound_mcp_port(forced, setting_running, bound_port);
                true
            }
            Err(err) => {
                eprintln!("design-editor mcp: failed to start on {port}: {err}");
                if port != 0 {
                    match de_host_services::mcp_live::McpLiveServer::start_with_wake(
                        0,
                        self.mcp_wake_callback(),
                    ) {
                        Ok(mut server) => {
                            server.note_editor(self.host.editor_state());
                            let bound_port = server.port();
                            eprintln!("design-editor mcp: fell back to 127.0.0.1:{bound_port}/mcp");
                            self.mcp_server = Some(server);
                            self.note_bound_mcp_port(forced, setting_running, bound_port);
                            return true;
                        }
                        Err(fallback_err) => {
                            eprintln!("design-editor mcp: fallback start failed: {fallback_err}");
                        }
                    }
                }
                // Couldn't start. Only clear the *persisted* toggle when the
                // user (not the transient force flag) requested it.
                if setting_running && !forced {
                    self.host
                        .editor_state_mut()
                        .editor_ui
                        .agent_settings
                        .mcp_server
                        .running = false;
                    self.host.mark_editor_state_dirty();
                }
                true
            }
        }
    }

    fn mcp_wake_callback(&self) -> impl Fn() + Send + Sync + 'static {
        let proxy = self.mcp_wake_proxy.clone();
        move || {
            if let Some(proxy) = proxy.as_ref() {
                let _ = proxy.send_event(super::DesktopEvent::McpWake);
            }
        }
    }

    /// Record the actually-bound MCP port. A forced (`--live-mcp`) launch
    /// updates the runtime force port only — never the persisted settings —
    /// so later reconciles see the bound port and don't restart, and a
    /// one-off `de start` leaves saved prefs untouched. A user-enabled
    /// server persists the bound port into settings (existing behavior).
    fn note_bound_mcp_port(&mut self, forced: bool, setting_running: bool, bound: u16) {
        if forced {
            self.force_live_mcp_port = Some(bound);
        } else if setting_running {
            let settings = &mut self
                .host
                .editor_state_mut()
                .editor_ui
                .agent_settings
                .mcp_server;
            if settings.port != bound {
                settings.port = bound;
                self.host.mark_editor_state_dirty();
            }
        }
    }

    pub(crate) fn poll_mcp_server(&mut self) -> bool {
        let document_epoch = self.host.document_epoch();
        let (outcome, pending_design_md, client, follow, saved) = {
            let Some(server) = self.mcp_server.as_mut() else {
                // No server, no connected agent.
                return self.sync_home_mcp_client(None);
            };
            server.set_document_epoch(document_epoch);
            server.set_now_ms(self.host.now_ms());
            server.set_document_path(self.current_path.as_deref());
            let outcome = server.pump(self.host.editor_state_mut());
            let pending_design_md = server.take_pending_design_md_request();
            let saved = server.take_saved_documents();
            let follow = server.take_follow_target();
            (
                outcome,
                pending_design_md,
                server.client_name(),
                follow,
                saved,
            )
        };
        for document in saved {
            self.apply_mcp_saved_document(&document);
        }
        let client_changed = self.sync_home_mcp_client(client);
        // Provider execution is deliberately outside the UI/server borrow and
        // on its own worker. This request contains bounded extension evidence,
        // not a snapshot of (or mutation to) the live document.
        if let Some(request) = pending_design_md {
            self.start_mcp_design_md_request(request);
        }
        if outcome.layout_dirty {
            self.host.mark_editor_state_dirty();
        }
        if outcome.document_edited {
            self.reveal_canvas_for_external_edit();
        }
        if let Some(target) = follow {
            self.follow_agent_board(&target);
        }
        if outcome.document_replaced {
            mark_external_document_replacement_dirty(self.host.editor_state_mut());
            // `ReplaceDocument` (whole-document MCP sync, e.g. TS
            // `setSyncDocument` parity) installs a fresh `EditorState` whose
            // revision restarts at 0 AND whose node ids can collide with ids
            // from the document just replaced — same aliasing risk as the
            // Figma-import path (see `app_handler.rs`'s
            // `figma_import_session::pump` handling). A gate-only
            // invalidation isn't enough here: stale `in_flight`/`completed`
            // node ids could suppress a same-id target in the new document,
            // or a still-pending job could apply its stale result to a
            // same-id node once it resolves. `reset()` drops the whole
            // session (sets + in-flight jobs + the scan gate) so the new
            // document starts clean.
            self.image_search.reset();
            self.last_painted_page = None;
            // The replaced document restarts at revision 0 / page 0, so its
            // LayerPanel row-model-cache key aliases the previous document's.
            // Rotate the owner so the next paint rebuilds the rows.
            self.host.force_rotate_layer_panel_owner();
        }
        outcome.repaint || client_changed
    }

    /// A file an agent saved joins Home's Recent list (its preview is
    /// already queued), just as a UI save would. A save of the document
    /// that is still open binds it like Save As (#403): name, title, Saved
    /// state and Cmd+S all follow the file, and edits made after the
    /// client's snapshot keep it dirty. A copy of another file
    /// (`sourceFilePath`) or a save from a document since replaced only
    /// touches Recent.
    pub(crate) fn apply_mcp_saved_document(
        &mut self,
        document: &de_host_services::mcp_live::McpSavedDocument,
    ) {
        let live = document
            .saved_from
            .filter(|from| self.names_live_document(from.document_epoch, from.generation));
        match live {
            Some(from) => {
                self.bind_saved_path(&document.path, true, from.generation, from.revision);
            }
            None => crate::settings_io::touch_recent(&mut self.host, &document.path),
        }
    }

    /// Mirror the live server's connected client into Home's MCP card and
    /// Settings ▸ MCP. Returns whether it changed (a repaint is due).
    fn sync_home_mcp_client(&mut self, client: Option<String>) -> bool {
        let home = &mut self.host.editor_state_mut().editor_ui.home;
        if home.mcp_client == client {
            return false;
        }
        home.mcp_client = client;
        self.host.mark_editor_state_dirty();
        true
    }

    /// A live MCP client edited the document: drop the Home overlay so the
    /// edit shows on the canvas instead of landing out of sight. The pump
    /// outcome already requests the repaint; this only invalidates state.
    /// Desktop-only: the web host has no live MCP pump to drive it.
    fn reveal_canvas_for_external_edit(&mut self) -> bool {
        let revealed = self
            .host
            .editor_state_mut()
            .editor_ui
            .home
            .reveal_for_external_edit();
        if revealed {
            self.host.mark_editor_state_dirty();
        }
        revealed
    }

    /// Bring the board an agent just added into view (#264): switch to its
    /// page when the write landed on another one, then pan to it, keeping
    /// the zoom unless the board does not fit at it.
    fn follow_agent_board(&mut self, target: &de_host_services::mcp_live::McpFollowTarget) {
        let state = self.host.editor_state_mut();
        if state.ui.active_page_index != target.page_index
            && state.set_active_page(target.page_index)
        {
            self.last_painted_page = None;
            self.host.mark_editor_state_dirty();
        }
        self.host
            .reveal_node(&target.node_id, self.viewport_width, self.viewport_height);
    }

    pub(crate) fn mcp_server_active(&self) -> bool {
        self.mcp_server.is_some()
    }

    /// Whether the live MCP server received a token-authed `de stop`
    /// (`design-editor/shutdown`) and the editor should quit.
    pub(crate) fn mcp_shutdown_requested(&self) -> bool {
        self.mcp_server
            .as_ref()
            .is_some_and(|server| server.shutdown_requested())
    }

    /// Publish (or retract) the live MCP server's port to the TS-compatible
    /// discovery file `~/.design-editor/.de-mcp-port` so the `de` CLI can find this
    /// editor's on-screen canvas. Called from the app lifecycle (after the
    /// launch bootstrap and after a settings-driven reconcile), NOT from
    /// `reconcile_mcp_server_from_settings` itself — keeping reconcile free
    /// of filesystem side effects so unit tests don't touch the real home
    /// directory. Best-effort; failures are non-fatal.
    pub(crate) fn publish_live_mcp_port(&self) {
        match self.mcp_server.as_ref() {
            Some(server) => crate::mcp_port_file::write(server.port(), server.token()),
            None => crate::mcp_port_file::remove(),
        }
    }

    pub(crate) fn reconcile_mcp_cli_integrations(
        &mut self,
        before: Option<([bool; 13], u16)>,
    ) -> bool {
        let Some((before_flags, before_port)) = before else {
            return false;
        };
        let settings = &self.host.editor_state().editor_ui.agent_settings;
        let after_flags = settings.mcp_cli_enabled;
        let port = settings.mcp_server.port;
        if before_flags == after_flags && before_port == port {
            return false;
        }

        let home_override = self.mcp_integrations_home.clone();
        let mut reverted = false;
        for (idx, cli) in de_editor_core::agent_settings::McpCli::ALL
            .iter()
            .copied()
            .enumerate()
        {
            let flag_changed = before_flags[idx] != after_flags[idx];
            let enabled_port_changed = before_port != port && after_flags[idx];
            if !flag_changed && !enabled_port_changed {
                continue;
            }
            // Test override targets a temp home (env-free); production reads
            // the real home (+ `CODEX_HOME`).
            let result = match &home_override {
                Some(home) => {
                    mcp_integrations::set_cli_enabled_at_home(cli, after_flags[idx], port, home)
                }
                None => mcp_integrations::set_cli_enabled(cli, after_flags[idx], port),
            };
            if let Err(err) = result {
                eprintln!(
                    "design-editor mcp: failed to update {} integration: {err}",
                    cli.label()
                );
                if flag_changed {
                    self.host
                        .editor_state_mut()
                        .editor_ui
                        .agent_settings
                        .mcp_cli_enabled[idx] = before_flags[idx];
                    self.host.mark_editor_state_dirty();
                    reverted = true;
                }
            }
        }
        reverted
    }
}

#[cfg(test)]
mod dirty_tests {
    use super::*;

    #[test]
    fn a_stopped_server_clears_the_connected_client() {
        let mut app = DesktopApp::new(None);
        app.mcp_server = None;
        app.host.editor_state_mut().editor_ui.home.mcp_client = Some("Codex".into());
        assert!(app.poll_mcp_server(), "clearing the client repaints");
        assert_eq!(app.host.editor_state().editor_ui.home.mcp_client, None);
        assert!(!app.poll_mcp_server(), "nothing changed the second time");
    }

    fn saved_from(app: &DesktopApp) -> de_host_services::mcp_live::McpSavedRevision {
        let state = app.host.editor_state();
        de_host_services::mcp_live::McpSavedRevision {
            document_epoch: app.host.document_epoch(),
            generation: state.document_generation(),
            revision: state.document_revision(),
        }
    }

    fn agent_save(
        path: &str,
        saved_from: Option<de_host_services::mcp_live::McpSavedRevision>,
    ) -> de_host_services::mcp_live::McpSavedDocument {
        de_host_services::mcp_live::McpSavedDocument {
            path: std::env::temp_dir().join(path),
            saved_from,
        }
    }

    fn lists_in_recent(app: &DesktopApp, path: &std::path::Path) -> bool {
        let path = path.to_string_lossy();
        app.host
            .editor_state()
            .editor_ui
            .recent_files
            .iter()
            .any(|recent| recent.path == path)
    }

    #[test]
    fn an_mcp_save_of_the_live_document_binds_it_like_save_as() {
        let mut app = DesktopApp::new(None);
        app.host.editor_state_mut().mark_document_changed();
        assert!(app.host.editor_state().is_dirty());
        let saved = agent_save("de-403-agent.de", Some(saved_from(&app)));

        app.apply_mcp_saved_document(&saved);

        let state = app.host.editor_state();
        assert!(!state.is_dirty(), "the file holds the live revision: Saved");
        assert_eq!(
            state.editor_ui.file_name_display.as_deref(),
            Some("de-403-agent.de")
        );
        assert_eq!(app.current_path.as_deref(), Some(saved.path.as_path()));
        assert!(lists_in_recent(&app, &saved.path));
    }

    #[test]
    fn edits_after_the_mcp_snapshot_keep_the_document_edited() {
        let mut app = DesktopApp::new(None);
        app.host.editor_state_mut().mark_document_changed();
        let saved = agent_save("de-403-later.de", Some(saved_from(&app)));
        app.host.editor_state_mut().mark_document_changed();

        app.apply_mcp_saved_document(&saved);

        assert!(
            app.host.editor_state().is_dirty(),
            "a newer edit stays Edited"
        );
        assert_eq!(app.current_path.as_deref(), Some(saved.path.as_path()));
    }

    #[test]
    fn an_mcp_copy_of_another_file_only_joins_recent() {
        let mut app = DesktopApp::new(None);
        app.host.editor_state_mut().mark_document_changed();
        let saved = agent_save("de-403-copy.de", None);

        app.apply_mcp_saved_document(&saved);

        assert!(lists_in_recent(&app, &saved.path));
        assert!(app.current_path.is_none());
        assert!(app.host.editor_state().is_dirty());
        assert!(app
            .host
            .editor_state()
            .editor_ui
            .file_name_display
            .is_none());
    }

    #[test]
    fn an_mcp_save_from_a_replaced_document_does_not_bind_the_new_one() {
        let mut app = DesktopApp::new(None);
        let saved = agent_save("de-403-stale.de", Some(saved_from(&app)));
        // A fresh document restarts at the same generation; only the host
        // epoch tells the two apart.
        app.host
            .replace_editor_state(de_editor_core::EditorState::new());
        assert_eq!(
            saved.saved_from.map(|from| from.generation),
            Some(app.host.editor_state().document_generation())
        );

        app.apply_mcp_saved_document(&saved);

        assert!(app.current_path.is_none());
        assert!(lists_in_recent(&app, &saved.path));
    }

    #[test]
    fn external_replace_is_dirty_even_though_replace_document_resets_revision() {
        let mut state = de_editor_core::EditorState::new();
        state.mark_saved_revision();
        state.replace_document(de_editor_core::EditorState::new().doc);
        assert!(!state.is_dirty(), "plain replace models a clean disk open");

        mark_external_document_replacement_dirty(&mut state);

        assert!(state.is_dirty());
        assert!(state.editor_ui.document_dirty);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use de_editor_core::agent_settings::McpCli;

    #[test]
    fn bootstrap_respects_native_disabled_state_over_persisted_toggle() {
        let home = std::env::temp_dir().join(format!(
            "design-editor-mcp-native-disabled-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".grok")).unwrap();
        std::fs::write(
            home.join(".grok/config.toml"),
            "[mcp_servers.design-editor]\nurl = \"http://127.0.0.1:3100/mcp\"\nenabled = false\n",
        )
        .unwrap();

        let mut app = DesktopApp::new(None);
        app.mcp_integrations_home = Some(home.clone());
        let index = McpCli::ALL
            .iter()
            .position(|cli| *cli == McpCli::GrokBuild)
            .unwrap();
        app.host
            .editor_state_mut()
            .editor_ui
            .agent_settings
            .mcp_cli_enabled[index] = true;

        assert!(app.bootstrap_mcp_runtime_from_settings());
        assert!(
            !app.host
                .editor_state()
                .editor_ui
                .agent_settings
                .mcp_cli_enabled[index]
        );
        assert!(!app.mcp_server_active());
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn external_edit_reveals_the_canvas_without_touching_entry_preference() {
        let mut app = DesktopApp::new(None);
        let ui = &mut app.host.editor_state_mut().editor_ui;
        ui.home.visible = true;
        ui.entry_surface = de_editor_core::EntrySurface::Home;

        assert!(app.reveal_canvas_for_external_edit());
        let ui = &app.host.editor_state().editor_ui;
        assert!(!ui.home.visible);
        assert_eq!(ui.entry_surface, de_editor_core::EntrySurface::Home);
        assert!(
            !app.reveal_canvas_for_external_edit(),
            "a canvas already in view is left alone"
        );
    }
}
