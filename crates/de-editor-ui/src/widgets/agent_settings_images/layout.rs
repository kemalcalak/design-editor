//! Geometry of the Images page: paint, hit-testing and the scroll height
//! all walk these rects.

use super::*;
use crate::widgets::agent_settings_controls::{button_width, CONTROL_H, SELECT_CHEVRON};
use crate::widgets::agent_settings_metrics::CONTENT_TAIL_PAD;
use crate::widgets::agent_settings_rows::{
    group_title_rect, row_control_rect, row_height, RowLines, GROUP_TITLE_BLOCK_H,
};
use crate::widgets::label_widths::LabelWidths;

/// The muted line over the search credentials.
const NOTE_H: f32 = 26.0;
/// Label column of a form row; the field takes the rest.
const LABEL_W: f32 = 150.0;
const TEST_W: f32 = 92.0;
const TEST_GAP: f32 = 8.0;
const REMOVE_W: f32 = 28.0;
const ACTIVE_DOT: f32 = 16.0;
/// Where a profile's name starts, past its "in use" mark.
pub(super) const PROFILE_TEXT_X: f32 = 28.0;
const PROFILE_FIELDS: usize = 5;
const PROFILE_FORM_PAD: f32 = 8.0;
pub(super) const PROVIDER_OPTION_H: f32 = 28.0;

fn one_line() -> f32 {
    row_height(RowLines::One)
}

/// The search section's title.
pub(super) fn search_title_rect(content: Rect) -> Rect {
    group_title_rect(content, content.origin.y)
}

/// The Openverse row; a press opens or closes its credentials.
pub(super) fn advanced_toggle_rect_for_ui(content: Rect) -> Rect {
    Rect::xywh(
        content.origin.x,
        content.origin.y + GROUP_TITLE_BLOCK_H,
        content.size.x,
        row_height(RowLines::Two),
    )
}

pub(super) fn search_note_rect(content: Rect) -> Rect {
    let row = advanced_toggle_rect_for_ui(content);
    Rect::xywh(
        content.origin.x,
        row.origin.y + row.size.y,
        content.size.x,
        NOTE_H,
    )
}

/// Row `index` under the note: the two credentials, then the link and Test.
pub(super) fn search_row_rect(content: Rect, index: usize) -> Rect {
    let note = search_note_rect(content);
    Rect::xywh(
        content.origin.x,
        note.origin.y + note.size.y + index as f32 * one_line(),
        content.size.x,
        one_line(),
    )
}

fn field_in(row: Rect) -> Rect {
    row_control_rect(row, (row.size.x - LABEL_W).max(48.0), CONTROL_H)
}

pub(super) fn search_field_rect_for_ui(content: Rect, index: usize) -> Rect {
    field_in(search_row_rect(content, index))
}

pub(super) fn register_link_rect_for_ui(content: Rect) -> Rect {
    let row = search_row_rect(content, 2);
    let w = (row.size.x - TEST_W - 60.0).clamp(44.0, 260.0);
    Rect::xywh(
        row.origin.x,
        row.origin.y + (row.size.y - CONTROL_H) / 2.0,
        w,
        CONTROL_H,
    )
}

pub(super) fn test_btn_rect_for_ui(content: Rect, settings: &AgentSettings) -> Rect {
    if !settings.images_advanced_open {
        return Rect::ZERO;
    }
    row_control_rect(search_row_rect(content, 2), TEST_W, CONTROL_H)
}

fn search_bottom(content: Rect, settings: &AgentSettings) -> f32 {
    let last = if settings.images_advanced_open {
        search_row_rect(content, 2)
    } else {
        advanced_toggle_rect_for_ui(content)
    };
    last.origin.y + last.size.y
}

/// The generation section's title.
pub(super) fn generation_title_rect(content: Rect, settings: &AgentSettings) -> Rect {
    group_title_rect(content, search_bottom(content, settings))
}

/// "Add", as wide as its label.
pub(super) fn add_btn_rect(
    content: Rect,
    settings: &AgentSettings,
    label: &str,
    widths: &mut LabelWidths<'_>,
) -> Rect {
    let width = button_width(widths, label, false);
    row_control_rect(generation_title_rect(content, settings), width, 24.0)
}

fn profiles_top(content: Rect, settings: &AgentSettings) -> f32 {
    let title = generation_title_rect(content, settings);
    title.origin.y + title.size.y
}

/// The line that stands in for an empty list.
pub(super) fn empty_rect(content: Rect, settings: &AgentSettings) -> Rect {
    Rect::xywh(
        content.origin.x,
        profiles_top(content, settings),
        content.size.x,
        one_line(),
    )
}

fn profile_row_h(settings: &AgentSettings, index: usize) -> f32 {
    if is_editing_profile(settings, index) {
        one_line() * (1 + PROFILE_FIELDS) as f32 + PROFILE_FORM_PAD
    } else {
        one_line()
    }
}

/// A profile's block: its row and, while it is edited, its form.
pub(super) fn profile_row_rect_for_ui(
    content: Rect,
    settings: &AgentSettings,
    index: usize,
) -> Rect {
    let above: f32 = (0..index).map(|i| profile_row_h(settings, i)).sum();
    Rect::xywh(
        content.origin.x,
        profiles_top(content, settings) + above,
        content.size.x,
        profile_row_h(settings, index),
    )
}

pub(in crate::widgets) fn content_height_for_ui(settings: &AgentSettings) -> f32 {
    let origin = Rect::ZERO;
    let list: f32 = (0..settings.image_gen_profiles.len())
        .map(|index| profile_row_h(settings, index))
        .sum();
    profiles_top(origin, settings) + list.max(one_line()) + CONTENT_TAIL_PAD
}

pub(super) fn profile_header_rect_for_ui(row: Rect) -> Rect {
    Rect::xywh(row.origin.x, row.origin.y, row.size.x, one_line())
}

pub(super) fn profile_active_indicator_rect(row: Rect) -> Rect {
    let header = profile_header_rect_for_ui(row);
    Rect::xywh(
        row.origin.x + 2.0,
        header.origin.y + (header.size.y - ACTIVE_DOT) / 2.0,
        ACTIVE_DOT,
        ACTIVE_DOT,
    )
}

pub(super) fn profile_active_target_rect(row: Rect) -> Rect {
    let header = profile_header_rect_for_ui(row);
    Rect::xywh(
        row.origin.x,
        header.origin.y,
        PROFILE_TEXT_X - 4.0,
        header.size.y,
    )
}

pub(super) fn profile_remove_rect_for_ui(row: Rect) -> Rect {
    row_control_rect(profile_header_rect_for_ui(row), REMOVE_W, CONTROL_H)
}

pub(super) fn profile_chevron_rect_for_ui(row: Rect) -> Rect {
    let remove = profile_remove_rect_for_ui(row);
    Rect::xywh(
        remove.origin.x - 8.0 - SELECT_CHEVRON,
        remove.origin.y + (remove.size.y - SELECT_CHEVRON) / 2.0,
        SELECT_CHEVRON,
        SELECT_CHEVRON,
    )
}

/// Form row `field_index` under a profile's header.
pub(super) fn profile_field_row_rect(row: Rect, field_index: usize) -> Rect {
    Rect::xywh(
        row.origin.x + PROFILE_TEXT_X,
        row.origin.y + (1 + field_index) as f32 * one_line(),
        (row.size.x - PROFILE_TEXT_X).max(0.0),
        one_line(),
    )
}

pub(super) fn profile_input_rect_for_ui(row: Rect, field: ImageGenField) -> Rect {
    let mut input = field_in(profile_field_row_rect(row, profile_field_index(field)));
    if matches!(field, ImageGenField::ApiKey) {
        input.size.x = (input.size.x - TEST_GAP - TEST_W).max(48.0);
    }
    input
}

pub(super) fn profile_test_btn_rect_for_ui(row: Rect) -> Rect {
    row_control_rect(
        profile_field_row_rect(row, profile_field_index(ImageGenField::ApiKey)),
        TEST_W,
        CONTROL_H,
    )
}

pub(super) fn profile_provider_rect_for_ui(row: Rect) -> Rect {
    field_in(profile_field_row_rect(row, 1))
}

/// The open provider list under its select.
pub(in crate::widgets) fn profile_provider_menu_rect(row: Rect) -> Rect {
    let provider = profile_provider_rect_for_ui(row);
    Rect::xywh(
        provider.origin.x,
        provider.origin.y + provider.size.y + 4.0,
        provider.size.x,
        PROVIDER_OPTION_H * ImageGenProvider::ALL.len() as f32,
    )
}

pub(in crate::widgets) fn profile_provider_option_rect_for_ui(
    row: Rect,
    option_index: usize,
) -> Rect {
    let menu = profile_provider_menu_rect(row);
    Rect::xywh(
        menu.origin.x,
        menu.origin.y + option_index as f32 * PROVIDER_OPTION_H,
        menu.size.x,
        PROVIDER_OPTION_H,
    )
}
