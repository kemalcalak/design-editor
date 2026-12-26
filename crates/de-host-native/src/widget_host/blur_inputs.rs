//! Blur-on-blank-press — DOM-parity input defocus.
//!
//! In the TS editor every chrome input is a DOM `<input>`, so a
//! mousedown anywhere outside it blurs (and commits) it for free. The
//! Rust shell tracks each input's focus by hand, so every press path
//! that lands on blank chrome — a panel gap, a popover dismiss, the
//! bare canvas — routes through `blur_text_inputs_on_blank_press` to
//! commit + defocus them all at once instead of leaving a stale caret
//! eating keystrokes.

use super::WidgetHostNative;

impl WidgetHostNative {
    /// True when any chrome text input holds keyboard focus.
    fn any_text_input_focused(&self) -> bool {
        let ui = &self.editor_state.ui;
        let eui = &self.editor_state.editor_ui;
        let git = &eui.git_panel;
        ui.property_focus.is_some()
            || eui.variable_row_focus.is_some()
            || eui.effect_param_focus.is_some()
            || eui.variables_theme_rename_axis.is_some()
            || eui.variables_variant_rename_value.is_some()
            // #20: preset dropdown's save-as-name input.
            || eui.preset_name_input_active()
            || self.variables_search_active()
            || eui.agent_settings.focus.is_some()
            || eui.chat_model_picker.open
            || self.editor_state.chat.focused
            || git.commit_focused
            || git.remote_focused
            || git.https_focused
            || git.branch_create_focused
            || git.author_name_focused
            || git.author_email_focused
            || git
                .clone_form
                .as_ref()
                .is_some_and(|form| form.focus.is_some())
    }

    /// Take the keyboard from fields that left the screen with the left
    /// panel or its tab: a letter would go on typing into a box nobody
    /// sees. Drafts stay; a rename commits, as it does on a click elsewhere.
    pub(in crate::widget_host) fn release_hidden_fields(&mut self) {
        use de_editor_core::LeftPanelTab;
        let ui = &mut self.editor_state.editor_ui;
        let shown = (ui.sidebar_open && !ui.preview.mode).then_some(ui.slides_panel.tab);
        if shown != Some(LeftPanelTab::Components) {
            ui.component_browser_search_focused = false;
            ui.component_browser_select_all = false;
        }
        if shown != Some(LeftPanelTab::Layers) {
            self.editor_state.rename_commit();
        }
        self.release_chat_without_room();
    }

    /// Put the keyboard in the chat's composer. Every other field lets go of
    /// it first, the way it does on a press elsewhere: most of them are asked
    /// for a typed letter before the composer is. A window with no room for
    /// the composer shows the Agent tab instead: the keys must not go to a
    /// field nobody sees.
    pub(in crate::widget_host) fn give_chat_the_keyboard(&mut self) {
        self.blur_text_inputs_on_blank_press();
        self.release_other_fields();
        self.editor_state.chat.focus_input_at_end(self.now_ms);
        if !self.chat_has_room() {
            let ui = &mut self.editor_state.editor_ui;
            ui.slides_panel.tab = de_editor_core::LeftPanelTab::Chat;
            ui.sidebar_open = true;
        }
    }

    /// Whether the chat is on screen once everything has settled: where it
    /// ends up, not where it is while a panel slides. The next letter comes
    /// long before the slide lands.
    fn chat_has_room(&mut self) -> bool {
        let motion = self.editor_state.editor_ui.panel_motion.take();
        let rect = self.ai_chat_rect(self.last_viewport_w, self.last_viewport_h);
        self.editor_state.editor_ui.panel_motion = motion;
        rect.is_some()
    }

    /// Every field but the chat's lets go of the keyboard, committing what
    /// it holds the way it does on a press elsewhere. Most of them are asked
    /// for a typed letter before the chat is, so one left focused would take
    /// what is typed into the composer.
    pub(in crate::widget_host) fn release_other_fields(&mut self) {
        self.release_chrome_fields();
        self.editor_state.rename_commit();
        self.editor_state.text_edit_commit();
        self.editor_state.color_picker_blur_hex();
        self.editor_state.color_picker_blur_rgb();
        de_editor_core::shader_source_editor::blur(&mut self.editor_state);
        self.close_font_picker();
        self.close_image_popovers_for_higher_overlay();
        let ui = &mut self.editor_state.editor_ui;
        ui.close_icon_picker();
        ui.component_browser_select_all = false;
    }

    /// The open panel or a narrow window can leave the chat pill no room.
    pub(in crate::widget_host) fn release_chat_without_room(&mut self) {
        if !self.editor_state.chat.focused {
            return;
        }
        if !self.chat_has_room() {
            self.editor_state.chat.blur_input(self.now_ms);
        }
    }

    /// Commit + defocus every chrome text input. Returns `true` when
    /// any input was focused (or the chat model-picker popover was
    /// open; it closes with the chat's input) so blank-press callers can report a visible change.
    pub(in crate::widget_host) fn blur_text_inputs_on_blank_press(&mut self) -> bool {
        let was_focused = self.any_text_input_focused();
        self.release_chrome_fields();
        self.editor_state.editor_ui.close_chat_model_picker();
        self.editor_state.chat.blur_input(self.now_ms);
        if was_focused {
            self.mark_dirty();
        }
        was_focused
    }

    /// The fields of the panels and dialogs commit or keep their draft, and
    /// let go of the keyboard.
    fn release_chrome_fields(&mut self) {
        // Property-panel family — chains the variables-header,
        // variable-row, and effect-param commits ahead of the
        // property-focus commit itself.
        self.commit_property_focus_if_any();
        // Settings-modal inputs (MCP port, agent / image-gen fields).
        self.commit_settings_focus_if_any();
        // Git-panel inputs — focus flags drop, drafts persist.
        let _ = self.editor_state.editor_ui.git_panel.defocus_text_inputs();
        let eui = &mut self.editor_state.editor_ui;
        // #20: the preset-name input discards on blur (TS closes the
        // popover's input on outside mousedown without saving).
        eui.variables_preset_name_focus = false;
        // Variables-panel search box defocuses; its typed filter
        // persists (TS keeps the input value on blur).
        eui.variables_search_focus = false;
        // The Components tab's search box lets go; its filter persists.
        eui.component_browser_search_focused = false;
    }
}
