//! Images tab of the settings modal.

use crate::theme::Theme;
use crate::widgets::agent_settings_i18n::t as t_settings;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};
use de_editor_core::agent_settings::{
    AgentSettings, ImageGenField, ImageGenProfile, ImageGenProvider, ImageSearchField,
    ImageTestStatus, SettingsFocus,
};
use de_editor_core::editor_ui_state::EditorUiState;
use de_editor_core::{AgentSettingsButton, ButtonPressTarget};

mod hit_test;
mod layout;
mod paint;

pub use hit_test::*;
use layout::*;
pub(super) use layout::{
    content_height_for_ui, profile_provider_menu_rect, profile_provider_option_rect_for_ui,
};
pub(super) use paint::paint_images_tab;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImagesHit {
    ToggleAdvanced,
    FocusSearchField(ImageSearchField),
    OpenRegisterLink,
    TestSearch,
    AddGenConfig,
    ToggleGenConfigEditor(usize),
    SetActiveGenConfig(usize),
    RemoveGenConfig(usize),
    TestGenConfig(usize),
    ToggleGenProviderMenu(usize),
    SelectGenProvider {
        index: usize,
        provider: ImageGenProvider,
    },
    FocusGenConfig {
        index: usize,
        field: ImageGenField,
    },
    None,
}

/// Scroll-content height of the Images tab for `settings` — shared by the
/// panel's paint and hit-test scroll clamps.
pub(super) fn responsive_content_height(settings: &AgentSettings) -> f32 {
    content_height_for_ui(settings)
}

/// Unscrolled rect for the active Images-tab input. Kept at the module
/// boundary so callers do not depend on the private layout spine.
pub(super) fn focused_input_rect_for_ui(
    content: Rect,
    settings: &AgentSettings,
    focus: SettingsFocus,
) -> Option<Rect> {
    match focus {
        SettingsFocus::ImageSearch(field) if settings.images_advanced_open => {
            let index = match field {
                ImageSearchField::ClientId => 0,
                ImageSearchField::ClientSecret => 1,
            };
            Some(search_field_rect_for_ui(content, index))
        }
        SettingsFocus::ImageGenProfile { index, field } => {
            settings.image_gen_profiles.get(index)?;
            let row = profile_row_rect_for_ui(content, settings, index);
            Some(profile_input_rect_for_ui(row, field))
        }
        _ => None,
    }
}

/// What a Test came back with; `None` before the first one.
pub(super) fn test_status_text(
    ui: &EditorUiState,
    status: ImageTestStatus,
) -> Option<&'static str> {
    let key = match status {
        ImageTestStatus::Idle => return None,
        ImageTestStatus::Testing => "settings.images.testing",
        ImageTestStatus::Valid => "settings.images.testPassed",
        ImageTestStatus::Invalid => "settings.images.testFailed",
    };
    Some(t_settings(ui, key))
}

fn has_search_credentials(settings: &AgentSettings) -> bool {
    !settings.openverse_client_id.trim().is_empty()
        || !settings.openverse_client_secret.trim().is_empty()
}

fn search_test_enabled(settings: &AgentSettings) -> bool {
    has_search_credentials(settings)
        && settings.images_search_test_status != ImageTestStatus::Testing
}

fn profile_test_enabled(profile: &ImageGenProfile) -> bool {
    !profile.api_key.trim().is_empty() && profile.test_status != ImageTestStatus::Testing
}

fn profile_field_index(field: ImageGenField) -> usize {
    match field {
        ImageGenField::Name => 0,
        ImageGenField::ApiKey => 2,
        ImageGenField::Model => 3,
        ImageGenField::BaseUrl => 4,
    }
}

fn image_gen_fields() -> [ImageGenField; 4] {
    use ImageGenField::*;
    [Name, ApiKey, Model, BaseUrl]
}

fn is_editing_profile(settings: &AgentSettings, index: usize) -> bool {
    matches!(
        settings.focus,
        Some(SettingsFocus::ImageGenProfile { index: i, .. }) if i == index
    )
}
