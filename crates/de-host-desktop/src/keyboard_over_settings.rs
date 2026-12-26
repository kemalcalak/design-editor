//! What still works while Settings is open (#402).
//!
//! The window covers the document, Home and the chat, so a key or menu item
//! must not reach them. Both ways in ([`DesktopApp::handle_key_pressed`],
//! [`DesktopApp::apply_menu_action`]) ask here first, and this is a list of
//! what passes, so a new shortcut is held back until it is named here: the
//! keys of a focused field, Escape, Settings' own chord, saving, and what
//! concerns the app or its window. Opening, New and Export wait until
//! Settings is closed, like under the other modals.

use winit::keyboard::{Key, NamedKey};

use crate::menu::MenuAction;
use crate::DesktopApp;

impl DesktopApp {
    /// Whether typed or composed text has no field to go to.
    pub(crate) fn settings_blocks_typing(&self) -> bool {
        self.host.settings_open() && !self.host.settings_field_focused()
    }

    /// Whether the open Settings window holds `key` back.
    pub(crate) fn settings_blocks_key(&self, key: &Key) -> bool {
        if !self.host.settings_open() {
            return false;
        }
        let field = self.host.settings_field_focused();
        let passes = match key {
            Key::Named(NamedKey::Escape) => true,
            Key::Named(
                NamedKey::ArrowLeft
                | NamedKey::ArrowRight
                | NamedKey::ArrowUp
                | NamedKey::ArrowDown
                | NamedKey::Home
                | NamedKey::End,
            ) => field,
            Key::Character(ch) if self.zoom_modifier && !self.alt_modifier => {
                match (ch.to_lowercase().as_str(), self.shift_modifier) {
                    (",", false) | ("s", _) => true,
                    ("a" | "c" | "x" | "v", false) => field,
                    _ => false,
                }
            }
            // Typing, Enter, Tab, Backspace, Delete.
            _ => field && !self.zoom_modifier,
        };
        !passes
    }

    /// Whether the open Settings window holds a menu item back.
    pub(crate) fn settings_blocks_menu(&self, action: MenuAction) -> bool {
        use MenuAction as A;
        if !self.host.settings_open() {
            return false;
        }
        match action {
            A::Cut | A::Copy | A::Paste | A::SelectAll => !self.host.settings_field_focused(),
            A::Save
            | A::SaveAs
            | A::ToggleFullscreen
            | A::Quit
            | A::CheckUpdates
            | A::OpenGithub => false,
            A::Home
            | A::New
            | A::Open
            | A::OpenRecent(_)
            | A::SaveAsTemplate
            | A::Export
            | A::Undo
            | A::Redo
            | A::Duplicate
            | A::Group
            | A::Ungroup
            | A::RenameLayers
            | A::FindLayers
            | A::CommandPalette
            | A::PathOp(_)
            | A::Present
            | A::TogglePrototypeLinks
            | A::TogglePixelGridSnap
            | A::TogglePixelGrid
            | A::CopyAs(_)
            | A::ToggleGitPanel
            | A::ToggleDesignMdPanel
            | A::ToggleComponentBrowserPanel => true,
        }
    }
}

#[cfg(test)]
#[path = "keyboard_over_settings_tests.rs"]
mod tests;
