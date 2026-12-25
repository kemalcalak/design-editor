//! The overlays Home itself opens, painted and pressed ABOVE the Home
//! takeover.
//!
//! Home is a full-surface takeover (see `paint.rs` / `press.rs`), but the
//! things it opens — the agent-settings modal and the Home-anchored chat
//! model picker — must sit above it. This module is
//! their seam: it runs ahead of `press_home` in the press ladder and
//! after the Home paint, mirroring the z-order those overlays hold over
//! the rest of the editor (modals above dropdowns, exactly like
//! `press_overlay_tiers` / `paint_topmost_overlays` order them).

use super::WidgetHostNative;
use crate::backend::NativeFrameBackend;
use de_editor_ui::widgets::ai_chat_model_picker::{
    max_picker_scroll, model_picker_hit, paint_model_picker, search_clear_hit, SelectHit,
};
use de_editor_ui::widgets::home_surface::home_model_picker_rects;
use de_editor_ui::widgets::{HomeSurface, PaintCx, Widget};
use de_editor_ui::{Point2D, Rect, RenderBackend};

impl WidgetHostNative {
    /// The overlay tier that runs BEFORE the Home takeover in the press
    /// ladder. `None` when Home (or nothing it opens) claims the press.
    pub(in crate::widget_host) fn press_home_overlays(
        &mut self,
        x: f32,
        y: f32,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Option<bool> {
        if !self.home_visible() {
            return None;
        }
        // Same z-order as the normal path: the settings modal (tier 1),
        // then the locale dropdown, then the model picker.
        if self.editor_state.editor_ui.agent_settings_open {
            return self
                .dispatch_agent_settings_press(x, y, viewport_width, viewport_height)
                .then_some(true);
        }
        if self.editor_state.editor_ui.locale_picker.open {
            let panel = self.locale_picker_rect(viewport_width);
            let point = Point2D::new(x, y);
            if let de_editor_ui::widgets::press_flow::LocalePickerPress::Outside =
                de_editor_ui::widgets::press_flow::press_locale_picker(
                    &mut self.editor_state,
                    panel,
                    point,
                )
            {
                de_editor_core::host_press_transitions::close_locale_picker(
                    &mut self.editor_state.editor_ui,
                );
            }
            self.mark_dirty();
            return Some(true);
        }
        if self.editor_state.editor_ui.chat_model_picker.open {
            return self.press_home_model_picker(x, y, viewport_width, viewport_height);
        }
        None
    }

    /// Paint the Home-opened overlays above the takeover: the agent-
    /// settings modal, the language menu, then the
    /// Home-anchored model picker.
    pub(in crate::widget_host) fn paint_home_overlays(
        &mut self,
        frame: &mut NativeFrameBackend<'_>,
        viewport_width: f32,
        viewport_height: f32,
    ) {
        if !self.home_visible() {
            return;
        }
        self.paint_agent_settings_modal_overlay(frame, viewport_width, viewport_height);
        if self.editor_state.editor_ui.locale_picker.open {
            let rect = self.locale_picker_rect(viewport_width);
            let picker =
                de_editor_ui::widgets::LocalePicker::for_editor_ui(&self.editor_state.editor_ui);
            let mut cx = PaintCx {
                backend: &mut *frame,
            };
            picker.paint(&mut cx, rect);
        }
        self.paint_home_model_picker(frame, viewport_width, viewport_height);
        self.paint_whats_new(frame, viewport_width, viewport_height);
        self.paint_update_modal(frame, viewport_width, viewport_height);
    }

    /// The agent-settings modal: dim scrim across the viewport plus the
    /// panel. Extracted from the normal-path paint so Home can share it.
    pub(in crate::widget_host) fn paint_agent_settings_modal_overlay(
        &mut self,
        frame: &mut NativeFrameBackend<'_>,
        viewport_width: f32,
        viewport_height: f32,
    ) {
        if !self.editor_state.editor_ui.agent_settings_open {
            return;
        }
        frame.fill_rect(
            Rect::xywh(0.0, 0.0, viewport_width, viewport_height),
            de_editor_ui::widgets::agent_settings_panel::window_scrim(
                &de_editor_ui::widgets::editor_state_ext::theme_for(&self.editor_state.editor_ui),
            ),
        );
        let (panel, panel_rect) = self.agent_settings_geometry(viewport_width, viewport_height);
        let mut cx = PaintCx {
            backend: &mut *frame,
        };
        panel.paint(&mut cx, panel_rect);
        drop(panel);
        if self.editor_state.editor_ui.editing_mcp_servers() {
            self.paint_shader_source_editor(frame, viewport_width, viewport_height);
        }
    }

    /// The Home-anchored picker card.
    fn paint_home_model_picker(
        &mut self,
        frame: &mut NativeFrameBackend<'_>,
        viewport_width: f32,
        viewport_height: f32,
    ) {
        if !self.editor_state.editor_ui.chat_model_picker.open {
            return;
        }
        let Some(card) = self.home_model_picker_geometry(viewport_width, viewport_height) else {
            return;
        };
        let ui = &self.editor_state.editor_ui;
        let models = &self.editor_state.chat.available_models;
        let offline =
            de_editor_ui::widgets::ai_chat_model_picker::offline_agents(&self.editor_state);
        let selected = self.editor_state.chat.selected_model;
        let locale = ui.locale;
        let mut cx = PaintCx {
            backend: &mut *frame,
        };
        paint_model_picker(
            &mut cx,
            &self.theme,
            card,
            models,
            &offline,
            selected,
            &ui.chat_model_picker,
            &ui.chat_model_picker_input,
            self.now_ms,
            locale,
        );
    }

    /// Resolve the Home-anchored picker rects from the live layout.
    pub(in crate::widget_host) fn home_model_picker_geometry(
        &self,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Option<Rect> {
        let surface = HomeSurface::for_editor_at(&self.editor_state, self.now_ms)?;
        let layout = surface.layout(viewport_width, viewport_height);
        let search = self
            .editor_state
            .editor_ui
            .chat_model_picker_input
            .text()
            .to_string();
        home_model_picker_rects(
            &layout,
            viewport_width,
            &self.editor_state.chat.available_models,
            &de_editor_ui::widgets::ai_chat_model_picker::offline_agents(&self.editor_state),
            &search,
        )
    }

    /// Press routing for the Home-anchored picker: rows select, the
    /// connect row opens the Agents settings tab, anything else closes.
    fn press_home_model_picker(
        &mut self,
        x: f32,
        y: f32,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Option<bool> {
        let point = Point2D::new(x, y);
        let Some(card) = self.home_model_picker_geometry(viewport_width, viewport_height) else {
            self.editor_state.editor_ui.close_chat_model_picker();
            self.mark_dirty();
            return Some(true);
        };
        let search = self
            .editor_state
            .editor_ui
            .chat_model_picker_input
            .text()
            .to_string();
        if search_clear_hit(card, point, &search) {
            self.editor_state
                .editor_ui
                .chat_model_picker_input
                .set_text("");
            self.mark_dirty();
            return Some(true);
        }
        let models = self.editor_state.chat.available_models.clone();
        let offline =
            de_editor_ui::widgets::ai_chat_model_picker::offline_agents(&self.editor_state);
        // An installed agent's Connect, and the "Manage providers &
        // agents…" footer (#26), before the row protocol.
        if let Some(provider) = de_editor_ui::widgets::ai_chat_model_picker::offline_agent_at(
            &self.editor_state.editor_ui.chat_model_picker,
            card,
            point,
            &models,
            &offline,
            &search,
        ) {
            self.editor_state
                .editor_ui
                .agent_settings
                .begin_provider_connect(provider);
            self.mark_dirty();
            return Some(true);
        }
        if de_editor_ui::widgets::ai_chat_model_picker::footer_rect(card).contains(point) {
            let ui = &mut self.editor_state.editor_ui;
            ui.close_chat_model_picker();
            ui.agent_settings.tab = de_editor_core::agent_settings::AgentSettingsTab::Agents;
            ui.agent_settings_open = true;
            self.mark_dirty();
            return Some(true);
        }
        let hit = model_picker_hit(
            &self.editor_state.editor_ui.chat_model_picker,
            card,
            point,
            &models,
            &offline,
            &search,
        );
        match hit {
            SelectHit::Row(index) => {
                // Same mutator the chat panel's picker uses — it updates
                // the selection and closes the picker.
                self.editor_state.select_chat_model(index);
            }
            SelectHit::Inside => {
                self.editor_state
                    .editor_ui
                    .chat_model_picker_input
                    .touch(self.now_ms);
            }
            SelectHit::Outside => {
                self.editor_state.editor_ui.close_chat_model_picker();
            }
        }
        self.mark_dirty();
        Some(true)
    }

    /// Hover bookkeeping for the Home-anchored picker: rows highlight,
    /// leaving the popover closes it (the chat picker's behavior).
    pub(in crate::widget_host) fn cursor_move_home_overlays(
        &mut self,
        x: f32,
        y: f32,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Option<bool> {
        if !self.home_visible() {
            return None;
        }
        let point = Point2D::new(x, y);
        if self.editor_state.editor_ui.locale_picker.open {
            use de_editor_ui::widgets::locale_picker::{LocalePicker, SelectHit};
            let panel = self.locale_picker_rect(viewport_width);
            let picker = LocalePicker::for_editor_ui(&self.editor_state.editor_ui);
            let hover = match picker.hit_popup(panel, point) {
                SelectHit::Row(idx) => Some(idx),
                SelectHit::Inside | SelectHit::Outside => None,
            };
            if hover != self.editor_state.editor_ui.locale_picker.hover {
                self.editor_state.editor_ui.locale_picker.hover = hover;
                self.mark_dirty();
            }
            return Some(true);
        }
        if !self.editor_state.editor_ui.chat_model_picker.open {
            return None;
        }
        let Some(card) = self.home_model_picker_geometry(viewport_width, viewport_height) else {
            return Some(true);
        };
        let search = self
            .editor_state
            .editor_ui
            .chat_model_picker_input
            .text()
            .to_string();
        let models = self.editor_state.chat.available_models.clone();
        let offline =
            de_editor_ui::widgets::ai_chat_model_picker::offline_agents(&self.editor_state);
        let hit = model_picker_hit(
            &self.editor_state.editor_ui.chat_model_picker,
            card,
            point,
            &models,
            &offline,
            &search,
        );
        let picker = &mut self.editor_state.editor_ui.chat_model_picker;
        let hover = match hit {
            SelectHit::Row(index) => Some(index),
            _ => None,
        };
        picker.hover = hover;
        // Hover must NOT dismiss. This popover is opened by a click and
        // closes on a click outside (the press path below); closing it
        // on mouse-out meant the cursor could not reach its own footer
        // row without the card vanishing on the way.
        self.mark_dirty();
        Some(true)
    }

    /// Wheel routing for the Home-anchored picker; `None` lets the Home
    /// stack (or anything below) keep the scroll.
    pub(in crate::widget_host) fn wheel_home_model_picker(
        &mut self,
        x: f32,
        y: f32,
        delta_y: f32,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Option<bool> {
        if !self.home_visible() || !self.editor_state.editor_ui.chat_model_picker.open {
            return None;
        }
        let point = Point2D::new(x, y);
        let card = self.home_model_picker_geometry(viewport_width, viewport_height)?;
        if !card.contains(point) {
            return None;
        }
        let search = self
            .editor_state
            .editor_ui
            .chat_model_picker_input
            .text()
            .to_string();
        let models = self.editor_state.chat.available_models.clone();
        let max = max_picker_scroll(
            &models,
            &de_editor_ui::widgets::ai_chat_model_picker::offline_agents(&self.editor_state),
            &search,
        );
        let picker = &mut self.editor_state.editor_ui.chat_model_picker;
        let next = (picker.scroll.offset - delta_y).clamp(0.0, max);
        if next != picker.scroll.offset {
            picker.scroll.offset = next;
            self.mark_dirty();
        }
        Some(true)
    }
}

#[cfg(test)]
#[path = "home_overlays_tests.rs"]
mod tests;
