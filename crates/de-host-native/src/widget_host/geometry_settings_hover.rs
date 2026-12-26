//! Agent-settings modal hover tracking for `WidgetHostNative`.
//!
//! Carved out of `geometry.rs` at the 800-line cap: the settings
//! panel's hover state is a wide tuple sweep (nav / provider cards /
//! MCP rows / image-search rows / preset rows), all written back to
//! `editor_state.editor_ui.agent_settings` with a single dirty mark.

use super::WidgetHostNative;
use de_editor_ui::Point2D;

impl WidgetHostNative {
    pub fn update_agent_settings_hover(&mut self, x: f32, y: f32) -> bool {
        use de_editor_core::AgentSettingsTab;
        // Nothing under the servers' JSON may light up.
        if self.editor_state.editor_ui.editing_mcp_servers() {
            return false;
        }
        self.refresh_layout_scene();
        let point = Point2D::new(x, y);
        let (
            new_nav,
            new_agents_row,
            new_preset_hover,
            new_model_hover,
            new_close_hover,
            new_copy_hover,
            new_image_search_test_hover,
            new_image_search_register_link_hover,
            new_image_add_hover,
            new_image_profile_header_hover,
            new_image_profile_remove_hover,
            new_image_profile_provider_hover,
            new_image_profile_test_hover,
            new_image_provider_option_hover,
        ) = {
            let (panel, panel_rect) =
                self.agent_settings_geometry(self.last_viewport_w, self.last_viewport_h);
            let nav = panel.nav_at(panel_rect, point);
            let tab = self.editor_state.editor_ui.agent_settings.tab;
            let is_agents = matches!(tab, AgentSettingsTab::Agents);
            let is_images = matches!(tab, AgentSettingsTab::Images);
            let agents_row = if is_agents {
                panel.agents_row_at(panel_rect, point)
            } else {
                None
            };
            let preset_hover = if is_agents {
                panel.builtin_preset_hover_at(panel_rect, point)
            } else {
                None
            };
            let model_hover = if is_agents {
                panel.agents_checklist_hover_at(panel_rect, point)
            } else {
                None
            };
            let hit = panel.hit_test(panel_rect, point);
            let close_hover = matches!(
                hit,
                de_editor_ui::widgets::agent_settings_panel::AgentSettingsHit::Close
            );
            let copy_hover = matches!(tab, AgentSettingsTab::Mcp)
                && matches!(
                    hit,
                    de_editor_ui::widgets::agent_settings_panel::AgentSettingsHit::CopyMcpClientConfig
                );
            let image_search_test_hover =
                is_images && panel.image_search_test_button_hover_at(panel_rect, point);
            let image_search_register_link_hover = is_images
                && matches!(
                    hit,
                    de_editor_ui::widgets::agent_settings_panel::AgentSettingsHit::OpenImageRegisterLink
                );
            let image_add_hover =
                is_images && panel.image_gen_add_button_hover_at(panel_rect, point);
            let image_profile_header_hover = if is_images {
                match hit {
                    de_editor_ui::widgets::agent_settings_panel::AgentSettingsHit::ToggleGenConfigEditor(
                        index,
                    ) => Some(index),
                    _ => None,
                }
            } else {
                None
            };
            let image_profile_remove_hover = if is_images {
                match hit {
                    de_editor_ui::widgets::agent_settings_panel::AgentSettingsHit::RemoveGenConfig(
                        index,
                    ) => Some(index),
                    _ => None,
                }
            } else {
                None
            };
            let image_profile_provider_hover = if is_images {
                match hit {
                    de_editor_ui::widgets::agent_settings_panel::AgentSettingsHit::ToggleGenProviderMenu(
                        index,
                    ) => Some(index),
                    _ => None,
                }
            } else {
                None
            };
            let image_profile_test_hover = if is_images {
                panel.image_gen_profile_test_button_hover_at(panel_rect, point)
            } else {
                None
            };
            let image_provider_option_hover = if is_images {
                match hit {
                    de_editor_ui::widgets::agent_settings_panel::AgentSettingsHit::SelectGenProvider {
                        index,
                        provider,
                    } => Some((index, provider)),
                    _ => None,
                }
            } else {
                None
            };
            (
                nav,
                agents_row,
                preset_hover,
                model_hover,
                close_hover,
                copy_hover,
                image_search_test_hover,
                image_search_register_link_hover,
                image_add_hover,
                image_profile_header_hover,
                image_profile_remove_hover,
                image_profile_provider_hover,
                image_profile_test_hover,
                image_provider_option_hover,
            )
        };
        let mut changed = self.update_settings_menu_hover(point);
        if new_nav != self.editor_state.editor_ui.agent_settings.hover_nav {
            self.editor_state.editor_ui.agent_settings.hover_nav = new_nav;
            changed = true;
        }
        if new_agents_row != self.editor_state.editor_ui.agent_settings.hover_agents_row {
            self.editor_state.editor_ui.agent_settings.hover_agents_row = new_agents_row;
            changed = true;
        }
        if new_preset_hover
            != self
                .editor_state
                .editor_ui
                .agent_settings
                .builtin_preset_menu_hover
        {
            self.editor_state
                .editor_ui
                .agent_settings
                .builtin_preset_menu_hover = new_preset_hover;
            changed = true;
        }
        if new_model_hover
            != self
                .editor_state
                .editor_ui
                .agent_settings
                .agents_checklist_hover
        {
            self.editor_state
                .editor_ui
                .agent_settings
                .agents_checklist_hover = new_model_hover;
            changed = true;
        }
        if new_close_hover
            != self
                .editor_state
                .editor_ui
                .agent_settings
                .hover_agent_settings_close
        {
            self.editor_state
                .editor_ui
                .agent_settings
                .hover_agent_settings_close = new_close_hover;
            changed = true;
        }
        if new_copy_hover
            != self
                .editor_state
                .editor_ui
                .agent_settings
                .hover_mcp_client_config_copy
        {
            self.editor_state
                .editor_ui
                .agent_settings
                .hover_mcp_client_config_copy = new_copy_hover;
            changed = true;
        }
        if new_image_search_test_hover
            != self
                .editor_state
                .editor_ui
                .agent_settings
                .hover_image_search_test_button
        {
            self.editor_state
                .editor_ui
                .agent_settings
                .hover_image_search_test_button = new_image_search_test_hover;
            changed = true;
        }
        if new_image_search_register_link_hover
            != self
                .editor_state
                .editor_ui
                .agent_settings
                .hover_image_search_register_link
        {
            self.editor_state
                .editor_ui
                .agent_settings
                .hover_image_search_register_link = new_image_search_register_link_hover;
            changed = true;
        }
        if new_image_add_hover
            != self
                .editor_state
                .editor_ui
                .agent_settings
                .hover_image_gen_add_button
        {
            self.editor_state
                .editor_ui
                .agent_settings
                .hover_image_gen_add_button = new_image_add_hover;
            changed = true;
        }
        if new_image_profile_header_hover
            != self
                .editor_state
                .editor_ui
                .agent_settings
                .hover_image_gen_profile_header
        {
            self.editor_state
                .editor_ui
                .agent_settings
                .hover_image_gen_profile_header = new_image_profile_header_hover;
            changed = true;
        }
        if new_image_profile_remove_hover
            != self
                .editor_state
                .editor_ui
                .agent_settings
                .hover_image_gen_profile_remove
        {
            self.editor_state
                .editor_ui
                .agent_settings
                .hover_image_gen_profile_remove = new_image_profile_remove_hover;
            changed = true;
        }
        if new_image_profile_provider_hover
            != self
                .editor_state
                .editor_ui
                .agent_settings
                .hover_image_gen_profile_provider
        {
            self.editor_state
                .editor_ui
                .agent_settings
                .hover_image_gen_profile_provider = new_image_profile_provider_hover;
            changed = true;
        }
        if new_image_profile_test_hover
            != self
                .editor_state
                .editor_ui
                .agent_settings
                .hover_image_gen_profile_test
        {
            self.editor_state
                .editor_ui
                .agent_settings
                .hover_image_gen_profile_test = new_image_profile_test_hover;
            changed = true;
        }
        if new_image_provider_option_hover
            != self
                .editor_state
                .editor_ui
                .agent_settings
                .hover_image_gen_provider_option
        {
            self.editor_state
                .editor_ui
                .agent_settings
                .hover_image_gen_provider_option = new_image_provider_option_hover;
            changed = true;
        }
        let (new_missing_hover, font_picker_hover, font_import_hover) = if matches!(
            self.editor_state.editor_ui.agent_settings.tab,
            de_editor_core::AgentSettingsTab::Fonts
        ) {
            use de_editor_ui::widgets::agent_settings_fonts::FontsHit;
            use de_editor_ui::widgets::agent_settings_panel::AgentSettingsHit;
            let (panel, panel_rect) =
                self.agent_settings_geometry(self.last_viewport_w, self.last_viewport_h);
            match panel.hit_test(panel_rect, point) {
                AgentSettingsHit::Fonts(FontsHit::ChooseFont(row)) => (
                    Some(de_editor_core::missing_fonts::MissingFontsHover::ChooseFile(row)),
                    None,
                    false,
                ),
                AgentSettingsHit::Fonts(FontsHit::RemoveImportedFont(row)) => (
                    Some(de_editor_core::missing_fonts::MissingFontsHover::RemoveImported(row)),
                    None,
                    false,
                ),
                AgentSettingsHit::Fonts(FontsHit::RemoveDownloadedFont(row)) => (
                    Some(de_editor_core::missing_fonts::MissingFontsHover::RemoveDownloaded(row)),
                    None,
                    false,
                ),
                AgentSettingsHit::Fonts(FontsHit::Download(row)) => (
                    Some(de_editor_core::missing_fonts::MissingFontsHover::Download(
                        row,
                    )),
                    None,
                    false,
                ),
                AgentSettingsHit::Fonts(FontsHit::SelectFont(index)) => (None, Some(index), false),
                AgentSettingsHit::Fonts(FontsHit::ImportFont(_)) => (None, None, true),
                _ => (None, None, false),
            }
        } else {
            (None, None, false)
        };
        if new_missing_hover != self.editor_state.editor_ui.missing_fonts_hover {
            self.editor_state.editor_ui.missing_fonts_hover = new_missing_hover;
            changed = true;
        }
        if font_picker_hover != self.editor_state.editor_ui.font_picker.hover {
            self.editor_state.editor_ui.font_picker.hover = font_picker_hover;
            changed = true;
        }
        if font_import_hover != self.editor_state.editor_ui.font_picker_import_hover {
            self.editor_state.editor_ui.font_picker_import_hover = font_import_hover;
            changed = true;
        }
        if changed {
            self.mark_dirty();
        }
        changed
    }

    /// The Settings controls without a hover field of their own: any button,
    /// and the open Language list's rows.
    fn update_settings_menu_hover(&mut self, point: Point2D) -> bool {
        use de_editor_ui::widgets::agent_settings_panel::AgentSettingsHit;
        let (panel, panel_rect) =
            self.agent_settings_geometry(self.last_viewport_w, self.last_viewport_h);
        let hit = panel.hit_test(panel_rect, point);
        drop(panel);
        let button = de_editor_ui::widgets::editor_state_ext::agent_settings_button(hit);
        let row = match hit {
            AgentSettingsHit::SelectLanguage(locale) => de_editor_core::Locale::ALL
                .iter()
                .position(|l| *l == locale),
            _ => None,
        };
        let settings = &mut self.editor_state.editor_ui.agent_settings;
        let changed = settings.hover_button != button || settings.language_menu.hover != row;
        settings.hover_button = button;
        settings.language_menu.hover = row;
        changed
    }
}
