//! `DesktopApp::handle_key_pressed` — the editor keyboard-shortcut
//! dispatch table. Split out of `app_handler.rs` to keep that file
//! under the repo's 800-line-per-file cap.

use crate::{persistence, DesktopApp};
use winit::keyboard::{Key, NamedKey};

// Paths the keyboard tests name.
#[cfg(test)]
pub(crate) use crate::keyboard_clipboard::html_paste_should_consume;
#[cfg(test)]
pub(crate) use crate::keyboard_clipboard_payload::ClipboardPayload;

impl DesktopApp {
    /// Dispatch a pressed key (`logical_key` + its `text`) — the
    /// editor's keyboard-shortcut table. Called from the winit
    /// `KeyboardInput` event in `app_handler.rs`.
    pub(crate) fn handle_key_pressed(&mut self, logical_key: &Key, text: Option<&str>) {
        use de_editor_core::ReorderDirection;
        // Settings covers everything below, a presentation included.
        if self.settings_blocks_key(logical_key) {
            return;
        }
        // A presentation claims its keys before the editor table below —
        // several of them (Backspace, Enter, Home, End, Space) have an
        // earlier arm there that would otherwise win. See
        // `keyboard_presenting`.
        if self.handle_presenting_key(logical_key) {
            self.request_redraw(true);
            return;
        }
        // The command palette (#395) owns every key while open, and its
        // chords open it. See `keyboard_palette`.
        if self.handle_palette_key(logical_key, text) {
            self.request_redraw(true);
            return;
        }
        let mut consumed = false;
        // Settings and Git inputs retain text, navigation, and clipboard
        // chords while blocking document shortcuts.
        let settings_focused = self.host.settings_focus_active()
            || self.host.git_commit_focus_active()
            || self.host.git_remote_focus_active()
            || self.host.git_https_focus_active()
            || self.host.git_author_focus_active()
            || self.host.git_branch_create_focus_active()
            || self.host.git_clone_input_active();
        let image_popover_open = {
            let panel = &self.host.editor_state().editor_ui.image_panel;
            panel.search_open || panel.generate_open
        };
        let prompt_center_open = self.host.editor_state().editor_ui.prompt_center.open;
        // The Rename-layers preview (#383) is modal: no chord may edit the
        // document behind it.
        let rename_layers_open = self.host.rename_layers_open();
        let home_visible = self.host.home_visible();
        // Settings opened over Home has the keys then, not the prompt or the
        // Recent list behind it.
        let home_owns_keys = self.host.home_owns_keys();
        let home_takes_arrows = home_owns_keys && !self.zoom_modifier && !settings_focused;
        match logical_key {
            // Named-key shortcuts fire only when no Cmd/Ctrl is held.
            Key::Named(NamedKey::Backspace) if !self.zoom_modifier => {
                consumed = self.host.apply_backspace();
            }
            // The settings-modal input takes forward deletion; the host
            // arm consumes the key while any settings field is focused,
            // so a Delete can never reach the canvas selection behind
            // the modal. The Git inputs below keep swallowing Delete via
            // the `!settings_focused` gate on the generic arm.
            Key::Named(NamedKey::Delete)
                if !self.zoom_modifier && self.host.settings_focus_active() =>
            {
                consumed = self.host.apply_delete();
            }
            Key::Named(NamedKey::Delete) if !self.zoom_modifier && !settings_focused => {
                consumed = self.host.apply_delete();
            }
            // Cmd/Ctrl+Enter — Present the active page from anywhere in
            // the editor, or leave Present (#157).
            Key::Named(NamedKey::Enter)
                if self.zoom_modifier
                    && !settings_focused
                    && !home_visible
                    && !prompt_center_open =>
            {
                consumed = self.host.toggle_present_with_cached_viewport();
            }
            // The chat's `@` popup (#398) owns Up / Down / Tab while open.
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown)
                if !self.zoom_modifier && self.host.chat_mention_popup_active() =>
            {
                consumed = self.host.apply_chat_mention_move(matches!(
                    logical_key,
                    Key::Named(NamedKey::ArrowDown)
                ));
            }
            Key::Named(NamedKey::Tab) if self.host.chat_mention_popup_active() => {
                consumed = self.host.apply_chat_mention_pick();
            }
            Key::Named(NamedKey::Enter) if !self.zoom_modifier => {
                consumed = self.host.apply_send();
                // apply_send may raise pending_send (chat send).
                if self.launch_chat_if_pending() {
                    self.request_redraw(true);
                }
            }
            Key::Named(NamedKey::ArrowLeft) if home_takes_arrows => {
                consumed = self.host.apply_home_caret(false, self.shift_modifier);
            }
            Key::Named(NamedKey::ArrowRight) if home_takes_arrows => {
                consumed = self.host.apply_home_caret(true, self.shift_modifier);
            }
            // Home's Recent pager (#487): PageUp / PageDown turn the page.
            Key::Named(NamedKey::PageUp | NamedKey::PageDown)
                if home_owns_keys && !self.zoom_modifier =>
            {
                self.host.step_home_recent_page(
                    if matches!(logical_key, Key::Named(NamedKey::PageUp)) {
                        -1
                    } else {
                        1
                    },
                );
                consumed = true;
            }
            // No arrow over Home reaches the editor under it; the servers'
            // JSON and a focused Settings field take theirs further down.
            Key::Named(
                NamedKey::ArrowUp
                | NamedKey::ArrowDown
                | NamedKey::ArrowLeft
                | NamedKey::ArrowRight,
            ) if home_visible && !settings_focused && !self.host.shader_source_editor_focused() => {
                consumed = true;
            }
            Key::Named(NamedKey::Space) if !self.zoom_modifier && !self.host.input_active_pub() => {
                // Transient space-pan (TS parity) — released in the
                // app handler's KeyboardInput Released arm.
                self.host.set_space_pan(true);
                consumed = true;
            }
            Key::Named(NamedKey::Escape) if !self.zoom_modifier => {
                consumed = self.host.apply_escape();
            }
            Key::Named(NamedKey::ArrowLeft) if prompt_center_open && !self.zoom_modifier => {
                consumed = self
                    .host
                    .apply_prompt_center_caret(false, self.shift_modifier);
            }
            Key::Named(NamedKey::ArrowRight) if prompt_center_open && !self.zoom_modifier => {
                consumed = self
                    .host
                    .apply_prompt_center_caret(true, self.shift_modifier);
            }
            Key::Named(
                NamedKey::ArrowLeft
                | NamedKey::ArrowRight
                | NamedKey::ArrowUp
                | NamedKey::ArrowDown,
            ) if prompt_center_open => consumed = true,
            Key::Named(ref arrow) if self.scene_template_owns_arrow(arrow) => {
                consumed = self.apply_scene_template_arrow(arrow);
            }
            Key::Named(ref key) if self.shader_editor_owns_key(key) => {
                consumed = self.apply_shader_editor_key(key);
            }
            // Preview (Play) mode owns Tab + arrows: Tab advances the
            // widget focus chain (the runner otherwise drops Tab as a
            // control char, so the user could never focus an input
            // without clicking), and arrows move the caret / selection
            // in the focused field. These must precede the editor arrow
            // arms below so preview wins while active.
            Key::Named(NamedKey::Tab) if self.host.preview_active() => {
                consumed = self.host.preview_focus(self.shift_modifier);
            }
            Key::Named(NamedKey::ArrowLeft) if self.host.preview_active() => {
                consumed = self
                    .host
                    .preview_dispatch_key("ArrowLeft", self.shift_modifier);
            }
            Key::Named(NamedKey::ArrowRight) if self.host.preview_active() => {
                consumed = self
                    .host
                    .preview_dispatch_key("ArrowRight", self.shift_modifier);
            }
            Key::Named(NamedKey::ArrowUp) if self.host.preview_active() => {
                consumed = self
                    .host
                    .preview_dispatch_key("ArrowUp", self.shift_modifier);
            }
            Key::Named(NamedKey::ArrowDown) if self.host.preview_active() => {
                consumed = self
                    .host
                    .preview_dispatch_key("ArrowDown", self.shift_modifier);
            }
            Key::Named(NamedKey::ArrowLeft) if !self.zoom_modifier && image_popover_open => {
                consumed = self
                    .host
                    .apply_image_panel_caret(false, self.shift_modifier);
            }
            Key::Named(NamedKey::ArrowRight) if !self.zoom_modifier && image_popover_open => {
                consumed = self.host.apply_image_panel_caret(true, self.shift_modifier);
            }
            Key::Named(NamedKey::ArrowLeft) if self.zoom_modifier && image_popover_open => {
                consumed = self.host.apply_image_panel_edge(false, self.shift_modifier);
            }
            Key::Named(NamedKey::ArrowRight) if self.zoom_modifier && image_popover_open => {
                consumed = self.host.apply_image_panel_edge(true, self.shift_modifier);
            }
            Key::Named(NamedKey::Home) if image_popover_open => {
                consumed = self.host.apply_image_panel_edge(false, self.shift_modifier);
            }
            Key::Named(NamedKey::End) if image_popover_open => {
                consumed = self.host.apply_image_panel_edge(true, self.shift_modifier);
            }
            // A single-line image-popover input has no vertical caret motion,
            // but still owns these keys. Never let them nudge the selected
            // image behind the popup.
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown)
                if !self.zoom_modifier && image_popover_open =>
            {
                consumed = true;
            }
            // The bare-arrow priority chains live in `keyboard_input_arrows`.
            Key::Named(NamedKey::ArrowUp) if !self.zoom_modifier && !settings_focused => {
                consumed = self.arrow_vertical(false);
            }
            Key::Named(NamedKey::ArrowDown) if !self.zoom_modifier && !settings_focused => {
                consumed = self.arrow_vertical(true);
            }
            Key::Named(NamedKey::ArrowLeft)
                if !self.zoom_modifier && self.host.settings_focus_active() =>
            {
                consumed = self.host.apply_settings_caret(false);
            }
            Key::Named(NamedKey::ArrowRight)
                if !self.zoom_modifier && self.host.settings_focus_active() =>
            {
                consumed = self.host.apply_settings_caret(true);
            }
            // Cmd/Ctrl+Left / Right — line start / end while the
            // inline canvas text editor is active (textarea Home/End
            // parity). Unbound otherwise, so a `false` just drops.
            Key::Named(NamedKey::ArrowLeft) if self.zoom_modifier && !settings_focused => {
                consumed = self.host.apply_text_edit_line_edge(false);
            }
            Key::Named(NamedKey::ArrowRight) if self.zoom_modifier && !settings_focused => {
                consumed = self.host.apply_text_edit_line_edge(true);
            }
            Key::Named(NamedKey::ArrowLeft) if !self.zoom_modifier && !settings_focused => {
                consumed = self.arrow_horizontal(false);
            }
            Key::Named(NamedKey::ArrowRight) if !self.zoom_modifier && !settings_focused => {
                consumed = self.arrow_horizontal(true);
            }
            // Cmd/Ctrl+Alt+U/S/I/X — path boolean ops (Paper.js
            // parity). Gated on `!settings_focused` so they
            // never mutate the document while a settings /
            // Git-commit input owns the keyboard.
            Key::Character(ref ch)
                if self.zoom_modifier
                    && self.alt_modifier
                    && !self.shift_modifier
                    && !settings_focused
                    && !prompt_center_open
                    && !rename_layers_open
                    && !image_popover_open =>
            {
                use de_editor_core::BooleanOp;
                match ch.to_lowercase().as_str() {
                    "u" => consumed = self.host.apply_boolean_op(BooleanOp::Union),
                    "s" => consumed = self.host.apply_boolean_op(BooleanOp::Subtract),
                    "i" => consumed = self.host.apply_boolean_op(BooleanOp::Intersect),
                    "x" => consumed = self.host.apply_boolean_op(BooleanOp::Exclude),
                    "k" => consumed = self.host.apply_create_component(),
                    // Cmd+Alt+C — Copy as PNG (#399); Figma's Shift+Cmd+C
                    // is the Code panel here.
                    "c" => {
                        consumed =
                            self.copy_selection_as(de_editor_core::copy_as::CopyAsFormat::Png)
                    }
                    _ => {}
                }
            }
            // `!alt_modifier`: Alt+Cmd combos belong solely to
            // the boolean-op arm above — without this, a gated
            // `Cmd+Alt+S` would fall through here and Save.
            Key::Character(ref ch)
                if self.zoom_modifier && !self.shift_modifier && !self.alt_modifier =>
            {
                let lower = ch.to_lowercase();
                if (prompt_center_open || rename_layers_open)
                    && !matches!(lower.as_str(), "a" | "c" | "v" | "x")
                {
                    consumed = true;
                } else {
                    match lower.as_str() {
                        "n" if home_visible => {
                            let outcome = persistence::run_action(
                                de_editor_core::editor_ui_state::FileAction::New,
                                &mut self.host,
                                &mut self.current_path,
                                self.window.as_ref(),
                            );
                            consumed = outcome == de_host_services::doc_io::ActionOutcome::Saved;
                            if consumed {
                                self.mark_document_saved();
                            }
                        }
                        // Cmd+, toggles the settings modal.
                        "," => consumed = self.host.apply_toggle_agent_settings(),
                        // Cmd/Ctrl+[ / ] — browse back / forward in Preview
                        // (#153), like a browser.
                        "[" if self.host.preview_active() => {
                            self.host.preview_history_step(false);
                            consumed = true;
                        }
                        "]" if self.host.preview_active() => {
                            self.host.preview_history_step(true);
                            consumed = true;
                        }
                        "s" => {
                            // Commit a pending variable edit before saving.
                            self.host.commit_variable_row_focus_if_any_pub();
                            consumed = self.request_background_save();
                        }
                        "o" => {
                            self.host.commit_variable_row_focus_if_any_pub();
                            consumed = persistence::handle_open(
                                &mut self.host,
                                &mut self.current_path,
                                self.window.as_ref(),
                            );
                            if consumed {
                                self.mark_document_saved();
                            }
                        }
                        // Clipboard chords target the focused input before canvas.
                        "c" => consumed = self.handle_cmd_copy(),
                        "x" => consumed = self.handle_cmd_cut(),
                        "v" => consumed = self.handle_cmd_paste(),
                        "a" => consumed = self.host.apply_select_all(),
                        _ if image_popover_open => consumed = true,
                        _ if settings_focused => {}
                        // Cmd+P mirrors the canvas Preview button.
                        "p" => {
                            consumed = self.host.toggle_preview_with_cached_viewport();
                        }
                        "d" => consumed = self.host.apply_duplicate(),
                        "z" => consumed = self.host.apply_undo(),
                        "y" => consumed = self.host.apply_redo(),
                        "g" => consumed = self.host.apply_group(),
                        // Cmd+E — Flatten the selection into one path (#388).
                        "e" => {
                            consumed = self.host.apply_path_operation(
                                de_editor_core::path_ops::PathOperation::Flatten,
                            )
                        }
                        // Cmd+J joins end points in vector edit mode (#387).
                        "j" => {
                            consumed =
                                self.host.apply_vector_join() || self.host.apply_toggle_chat()
                        }
                        // Cmd/Ctrl+\ — open / close the left panel (#86).
                        "\\" => consumed = self.host.apply_toggle_panel(),
                        // Cmd/Ctrl+T — open a fresh chat tab (MT.3). Preserves
                        // existing tabs and leaves any in-flight run bound to its
                        // own tab. Gated after the `settings_focused` swallow like
                        // the other chrome chords (Cmd+J), so it doesn't fire while
                        // a settings / Git input owns the keyboard.
                        "t" => {
                            self.new_chat_tab();
                            consumed = true;
                        }
                        _ => {}
                    }
                }
            }
            // `!alt_modifier` for the same reason as the
            // Cmd-only arm — Alt+Cmd is the boolean arm's alone.
            Key::Character(ref ch)
                if self.zoom_modifier && self.shift_modifier && !self.alt_modifier =>
            {
                if prompt_center_open || rename_layers_open {
                    consumed = true;
                } else {
                    match ch.to_lowercase().as_str() {
                        // Cmd+Shift+S = Save As; always allowed.
                        "s" => {
                            self.host.commit_variable_row_focus_if_any_pub();
                            consumed = self.request_background_save_as();
                        }
                        "p" => {
                            self.host.commit_variable_row_focus_if_any_pub();
                            persistence::run_action(
                                de_editor_core::editor_ui_state::FileAction::ExportImage,
                                &mut self.host,
                                &mut self.current_path,
                                self.window.as_ref(),
                            );
                            consumed = true;
                        }
                        _ if image_popover_open => consumed = true,
                        _ if settings_focused => {}
                        "z" => consumed = self.host.apply_redo(),
                        "g" => consumed = self.host.apply_ungroup(),
                        // Cmd+Shift+R — Rename layers (#383).
                        "r" => consumed = self.host.apply_open_rename_layers(),
                        // Cmd+Shift+O — Outline stroke (#388).
                        "o" => {
                            consumed = self.host.apply_path_operation(
                                de_editor_core::path_ops::PathOperation::OutlineStroke,
                            )
                        }
                        "c" => consumed = self.host.apply_toggle_code_panel(),
                        "v" => consumed = self.host.apply_toggle_variables_panel(),
                        "d" => consumed = self.host.apply_toggle_design_md_panel(),
                        "k" => consumed = self.host.apply_toggle_component_browser(),
                        "f" => consumed = self.host.apply_open_figma_import(),
                        "h" => consumed = self.host.apply_open_html_import(),
                        // Cmd+Shift+' — Snap to pixel grid (#399, Figma's
                        // chord; `"` is Shift+' on US layouts).
                        "'" | "\"" => consumed = self.host.apply_toggle_pixel_grid_snap(),
                        _ => {}
                    }
                }
            }
            // Shift+' — View ▸ Pixel grid (#399). Ahead of the bare-letter
            // arm, which would otherwise type nothing and drop it.
            Key::Character(ref ch)
                if !self.zoom_modifier
                    && self.shift_modifier
                    && !self.alt_modifier
                    && !settings_focused
                    && !home_visible
                    && !self.host.input_active_pub()
                    && matches!(ch.as_str(), "'" | "\"") =>
            {
                consumed = self.host.apply_toggle_pixel_grid();
            }
            // Shift+H / Shift+V — flip the selection (#90). Ahead of the
            // bare-letter arm below, which ignores Shift and would read
            // them as H (Hand) / V (Select).
            Key::Character(ref ch)
                if !self.zoom_modifier
                    && self.shift_modifier
                    && !self.alt_modifier
                    && !self.host.input_active_pub()
                    && de_editor_core::FlipAxis::from_shortcut_key(ch.as_str()).is_some() =>
            {
                if let Some(axis) = de_editor_core::FlipAxis::from_shortcut_key(ch.as_str()) {
                    let _ = self.host.apply_flip(axis);
                }
                consumed = true;
            }
            // Single-letter tool switches (no modifier). Only
            // fire when no input is focused so typing in a
            // text node / chat / rename doesn't switch tools.
            Key::Character(ref ch) if !self.zoom_modifier && !self.host.input_active_pub() => {
                let lower = ch.to_lowercase();
                let mut handled = true;
                match lower.as_str() {
                    "v" => self.host.apply_set_tool(de_editor_core::Tool::Select),
                    "r" => self.host.apply_set_tool(de_editor_core::Tool::Rect),
                    "o" => self.host.apply_set_tool(de_editor_core::Tool::Ellipse),
                    "l" => self.host.apply_set_tool(de_editor_core::Tool::Line),
                    "t" => self.host.apply_set_tool(de_editor_core::Tool::Text),
                    "f" => self.host.apply_set_tool(de_editor_core::Tool::Frame),
                    // Shift+P — the freehand Pencil (#88); bare P stays Pen.
                    "p" if self.shift_modifier => {
                        self.host.apply_set_tool(de_editor_core::Tool::Pencil)
                    }
                    "p" => self.host.apply_set_tool(de_editor_core::Tool::Pen),
                    "y" => self.host.apply_set_tool(de_editor_core::Tool::Polygon),
                    "h" => self.host.apply_set_tool(de_editor_core::Tool::Hand),
                    "n" => self.host.apply_set_tool(de_editor_core::Tool::Note),
                    // K — the Scale tool (#394); Cmd+Shift+K stays Components.
                    "k" => self.host.apply_set_tool(de_editor_core::Tool::Scale),
                    // Q toggles lasso selection in vector edit mode (#387).
                    "q" => handled = self.host.apply_vector_lasso_toggle(),
                    "[" => {
                        consumed = self.host.apply_reorder(ReorderDirection::Down);
                        handled = false;
                    }
                    "]" => {
                        consumed = self.host.apply_reorder(ReorderDirection::Up);
                        handled = false;
                    }
                    _ => handled = false,
                }
                if handled {
                    consumed = true;
                }
            }
            // `[` / `]` — z-order reorder when an input is focused (still gated by apply_reorder internally).
            Key::Character(ref ch) if !self.zoom_modifier => match ch.as_str() {
                "[" if !settings_focused && !self.host.input_active_pub() => {
                    consumed = self.host.apply_reorder(ReorderDirection::Down)
                }
                "]" if !settings_focused && !self.host.input_active_pub() => {
                    consumed = self.host.apply_reorder(ReorderDirection::Up)
                }
                _ => {
                    if let Some(s) = text {
                        for c in s.chars() {
                            if !c.is_control() && self.host.apply_text(c) {
                                consumed = true;
                            }
                        }
                    }
                }
            },
            _ => {
                // Unbound Cmd/Ctrl chords must not type into an input.
                if !self.zoom_modifier {
                    if let Some(s) = text {
                        for c in s.chars() {
                            if !c.is_control() && self.host.apply_text(c) {
                                consumed = true;
                            }
                        }
                    }
                }
            }
        }
        if consumed {
            self.request_redraw(true);
        }
    }
}

#[path = "keyboard_over_settings.rs"]
mod over_settings;

#[cfg(test)]
#[path = "keyboard_input_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "keyboard_settings_tests.rs"]
mod settings_tests;
