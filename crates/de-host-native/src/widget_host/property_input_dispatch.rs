//! Native property/modal dispatchers extracted from the main action match.

use super::super::WidgetHostNative;
use de_editor_core::PropertyFocus;
use de_editor_ui::widgets::property_panel_commit as commit;

impl WidgetHostNative {
    /// Commit the floating image-fill editor's numeric draft before an action
    /// hides or replaces that editor. Keeping this guard here gives every
    /// close path the same focus/draft cleanup without disturbing unrelated
    /// property inputs.
    pub(in crate::widget_host) fn commit_image_tile_scale_focus_if_any(&mut self) -> bool {
        if self.editor_state.ui.property_focus != Some(PropertyFocus::ImageTileScale) {
            return false;
        }
        self.commit_property_focus_if_any();
        true
    }

    /// Export-dialog press dispatcher.
    pub(in crate::widget_host) fn dispatch_export_dialog_press(
        &mut self,
        x: f32,
        y: f32,
        viewport_w: f32,
        viewport_h: f32,
    ) {
        use de_editor_core::editor_ui_state::FileAction;
        use de_editor_ui::widgets::export_dialog::{
            scale_from_index, ExportDialog, ExportDialogHit,
        };
        let dlg = ExportDialog::centered(viewport_w, viewport_h);
        let point = de_editor_ui::Point2D::new(x, y);
        let hit = dlg.hit_test(point, self.editor_state.editor_ui.export_format);
        self.editor_state.editor_ui.pressed_button = hit
            .map(de_editor_ui::widgets::editor_state_ext::export_dialog_button)
            .map(de_editor_core::ButtonPressTarget::ExportDialog);
        match hit {
            Some(ExportDialogHit::Format(f)) => {
                self.editor_state
                    .editor_ui
                    .set_export_format(de_editor_ui::widgets::editor_state_ext::export_format(f));
            }
            Some(ExportDialogHit::Scale(i)) => {
                self.editor_state.editor_ui.export_scale = scale_from_index(i);
            }
            Some(ExportDialogHit::Cancel) => {
                self.editor_state.editor_ui.export_dialog_open = false;
                self.editor_state.editor_ui.export_dialog_hover = None;
            }
            Some(ExportDialogHit::Export) => {
                self.editor_state.editor_ui.export_dialog_open = false;
                self.editor_state.editor_ui.export_dialog_hover = None;
                self.editor_state.editor_ui.pending_file_action =
                    Some(FileAction::ExportImageConfirm);
            }
            None => {
                // No control hit — blank press (inside chrome or
                // outside the dialog): blur the chrome text inputs.
                self.blur_text_inputs_on_blank_press();
                if !dlg.contains(point) {
                    // Outside click — dismiss like Cancel.
                    self.editor_state.editor_ui.export_dialog_open = false;
                    self.editor_state.editor_ui.export_dialog_hover = None;
                }
            }
        }
        self.mark_dirty();
    }

    /// Figma-import-modal press dispatcher.
    pub(in crate::widget_host) fn dispatch_figma_import_press(
        &mut self,
        x: f32,
        y: f32,
        viewport_w: f32,
        viewport_h: f32,
    ) {
        use de_editor_core::editor_ui_state::FileAction;
        use de_editor_ui::widgets::figma_import::{FigmaImportHit, FigmaImportModal};
        let modal = FigmaImportModal::for_editor(&self.editor_state);
        let panel_rect = modal.rect(viewport_w, viewport_h);
        let hit = modal.hit_test(panel_rect, de_editor_ui::Point2D::new(x, y));
        self.editor_state.editor_ui.pressed_button =
            de_editor_ui::widgets::editor_state_ext::figma_import_button(hit)
                .map(de_editor_core::ButtonPressTarget::FigmaImport);
        match hit {
            FigmaImportHit::Close => {
                if modal.page_selection_active() {
                    self.editor_state.editor_ui.pending_file_action = Some(
                        FileAction::FinishFigmaImport(de_editor_core::FigmaImportSelection::Cancel),
                    );
                }
                self.editor_state.editor_ui.figma_import_open = false;
                self.editor_state.editor_ui.figma_import_hover = None;
            }
            FigmaImportHit::Outside => {
                // Outside click — blank press: dismiss + blur inputs.
                self.blur_text_inputs_on_blank_press();
                if modal.page_selection_active() {
                    self.editor_state.editor_ui.pending_file_action = Some(
                        FileAction::FinishFigmaImport(de_editor_core::FigmaImportSelection::Cancel),
                    );
                }
                self.editor_state.editor_ui.figma_import_open = false;
                self.editor_state.editor_ui.figma_import_hover = None;
            }
            FigmaImportHit::DropZone => {
                use de_editor_core::figma_import_state::ImportSource;
                self.editor_state.editor_ui.pending_file_action =
                    Some(match self.editor_state.editor_ui.import_source {
                        ImportSource::Figma => FileAction::ImportFigma,
                        ImportSource::Html => FileAction::ImportHtml,
                    });
                self.editor_state.editor_ui.figma_import_open = false;
                self.editor_state.editor_ui.figma_import_hover = None;
            }
            FigmaImportHit::Page(index) => {
                self.editor_state.editor_ui.pending_file_action =
                    Some(FileAction::FinishFigmaImport(
                        de_editor_core::FigmaImportSelection::Page(index),
                    ));
                self.editor_state.editor_ui.figma_import_open = false;
                self.editor_state.editor_ui.figma_import_hover = None;
            }
            FigmaImportHit::ImportAll => {
                self.editor_state.editor_ui.pending_file_action = Some(
                    FileAction::FinishFigmaImport(de_editor_core::FigmaImportSelection::All),
                );
                self.editor_state.editor_ui.figma_import_open = false;
                self.editor_state.editor_ui.figma_import_hover = None;
            }
            FigmaImportHit::Inside => {
                // Blank press on modal chrome — blur chrome inputs.
                self.blur_text_inputs_on_blank_press();
            }
        }
        self.mark_dirty();
    }

    /// File-menu press dispatcher.
    pub(in crate::widget_host) fn dispatch_file_menu_press(
        &mut self,
        x: f32,
        y: f32,
        viewport_width: f32,
    ) {
        use de_editor_core::editor_ui_state::FileAction;
        use de_editor_ui::widgets::file_menu::{FileMenu, FileMenuChoice, MenuHit};
        use de_editor_ui::widgets::press_flow::{self, FileMenuStep};
        self.refresh_layout_scene();
        let anchor = de_editor_ui::widgets::host_overlay_geometry::file_menu_anchor(
            &self.editor_state,
            viewport_width,
            self.last_viewport_h,
        );
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let menu = FileMenu::from_editor_ui(&self.editor_state.editor_ui, now_secs);
        let menu_rect = menu.rect_at(anchor);
        let point = de_editor_ui::Point2D::new(x, y);
        match menu.hit(menu_rect, point) {
            MenuHit::Row(row) => {
                let Some(choice) = menu.choice_for_row(row) else {
                    return;
                };
                if let Some(step) = press_flow::apply_file_menu_app_choice(
                    &mut self.editor_state,
                    choice,
                    self.now_ms,
                ) {
                    match step {
                        FileMenuStep::Handled => {}
                        FileMenuStep::SettingsOpened => {
                            // The modal paints above the inspector: release
                            // its whole input family first.
                            self.release_property_keyboard_owner();
                        }
                        FileMenuStep::Toolbar(action) => {
                            self.dispatch_toolbar_action(action);
                        }
                        FileMenuStep::Fullscreen => {
                            // The widget host doesn't own the winit window —
                            // raise an intent the desktop runner consumes.
                            self.editor_state.editor_ui.pending_fullscreen_toggle = true;
                        }
                        FileMenuStep::Git => self.toggle_git_panel(),
                        FileMenuStep::Present => {
                            self.toggle_present_with_cached_viewport();
                        }
                    }
                    self.mark_dirty();
                    return;
                }
                if choice == FileMenuChoice::NewFromTemplate {
                    self.editor_state
                        .editor_ui
                        .open_scene_template_center(self.now_ms);
                    self.editor_state.editor_ui.file_menu_open = false;
                    self.editor_state.editor_ui.file_menu.hover = None;
                    self.mark_dirty();
                    return;
                }
                if choice == FileMenuChoice::SaveAsTemplate {
                    self.editor_state
                        .editor_ui
                        .scene_template_center
                        .request_save_current();
                    self.editor_state.editor_ui.file_menu_open = false;
                    self.editor_state.editor_ui.file_menu.hover = None;
                    self.mark_dirty();
                    return;
                }
                self.editor_state.editor_ui.pending_file_action = Some(match choice {
                    FileMenuChoice::Home => FileAction::Home,
                    FileMenuChoice::NewFile => FileAction::New,
                    FileMenuChoice::OpenFile => FileAction::Open,
                    FileMenuChoice::Save => FileAction::Save,
                    FileMenuChoice::SaveAs => FileAction::SaveAs,
                    FileMenuChoice::ExportImage => FileAction::ExportImage,
                    FileMenuChoice::ExportAllFrames => FileAction::ExportAllFrames,
                    FileMenuChoice::ExportSlideshowHtml => FileAction::ExportSlideshowHtml,
                    FileMenuChoice::ExportPptx => FileAction::ExportPptx,
                    FileMenuChoice::OpenRecent(i) => {
                        match self.editor_state.editor_ui.visible_recent_at(i) {
                            Some(recent) => FileAction::OpenRecent(recent.path.clone()),
                            None => return,
                        }
                    }
                    FileMenuChoice::ClearRecent => FileAction::ClearRecent,
                    // Handled above — they open a panel or act on the app
                    // rather than queuing a file action.
                    FileMenuChoice::NewFromTemplate
                    | FileMenuChoice::SaveAsTemplate
                    | FileMenuChoice::Import
                    | FileMenuChoice::Undo
                    | FileMenuChoice::Redo
                    | FileMenuChoice::Present
                    | FileMenuChoice::PrototypeLinks
                    | FileMenuChoice::PixelGrid
                    | FileMenuChoice::Tool(_) => return,
                });
                self.editor_state.editor_ui.file_menu_open = false;
                self.editor_state.editor_ui.file_menu.hover = None;
                self.mark_dirty();
            }
            MenuHit::Inside => {}
            MenuHit::Outside => {
                // Miss — the dismissing click is a blank press.
                self.blur_text_inputs_on_blank_press();
                self.editor_state.editor_ui.file_menu_open = false;
                self.editor_state.editor_ui.file_menu.hover = None;
                self.mark_dirty();
            }
        }
    }

    /// Export quick-menu press dispatcher. The row → `FileAction` walk is
    /// shared with the web host; only the blur / repaint tail is native.
    pub(in crate::widget_host) fn dispatch_export_quick_menu_press(
        &mut self,
        x: f32,
        y: f32,
        viewport_width: f32,
    ) {
        use de_editor_ui::widgets::press_flow::{self, ExportQuickMenuPress};
        self.refresh_layout_scene();
        let panel_rect = self.export_quick_menu_rect(viewport_width);
        match press_flow::press_export_quick_menu(
            &mut self.editor_state,
            panel_rect,
            de_editor_ui::Point2D::new(x, y),
        ) {
            ExportQuickMenuPress::Swallow => {}
            ExportQuickMenuPress::Applied => self.mark_dirty(),
            ExportQuickMenuPress::Outside => {
                // Silent outside-close is a blank press — blur inputs too.
                self.blur_text_inputs_on_blank_press();
                de_editor_core::host_press_transitions::close_export_quick_menu(
                    &mut self.editor_state.editor_ui,
                );
                self.mark_dirty();
            }
        }
    }

    /// Commit a pending effect-parameter edit (Effects section's
    /// editable value box). Parses the shared draft and writes it
    /// via `SetEffectParam`; a non-numeric draft is discarded.
    pub(in crate::widget_host) fn commit_effect_param_focus_if_any(&mut self) {
        if commit::commit_effect_param_focus(&mut self.editor_state) {
            self.mark_dirty();
        }
    }

    pub(in crate::widget_host) fn commit_property_focus_if_any(&mut self) {
        // Commit any pending variable-row / effect-param edit first.
        self.commit_variables_panel_header_focus_if_any();
        self.commit_variable_row_focus_if_any();
        self.commit_effect_param_focus_if_any();
        // Scale section (#394): scaled about the resolved bounds.
        if self
            .editor_state
            .ui
            .property_focus
            .is_some_and(|f| f.is_scale())
        {
            self.refresh_layout_scene();
            let scene = &self.layout_scene;
            let scaled = de_editor_ui::widgets::property_panel_scale::commit_scale_focus(
                &mut self.editor_state,
                scene,
                self.now_ms,
            );
            if scaled.is_some() {
                self.invalidate_live_scene_for_rebuild();
                self.mark_dirty();
            }
            return;
        }
        if commit::commit_property_focus(&mut self.editor_state) {
            self.mark_dirty();
        }
    }
}
