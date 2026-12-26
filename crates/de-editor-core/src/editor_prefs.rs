//! Small preferences of the editor itself (#402): how the wheel, the arrow
//! keys, the agent's cursor and the chrome's motion behave. The desktop keeps
//! them in `ui.json`; `editor_ui.prefs` holds the live values.

/// How large the agent's cursor and its name are drawn on the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentCursorSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl AgentCursorSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    /// Times the medium size.
    pub const fn scale(self) -> f32 {
        match self {
            Self::Small => 0.75,
            Self::Medium => 1.0,
            Self::Large => 1.5,
        }
    }

    /// Stable id for persistence.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|size| size.id() == id)
    }
}

/// How large the chat's messages and draft are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatTextSize {
    #[default]
    Small,
    Medium,
    Large,
}

impl ChatTextSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    /// Stable id for persistence.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|size| size.id() == id)
    }
}

/// The on/off preferences here, as the General page's switches name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditorSwitch {
    Animations,
    WheelZooms,
    InvertWheelZoom,
    AgentCursorName,
}

/// The largest arrow-key step Settings takes, in document pixels.
pub const MAX_NUDGE_PX: u16 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditorPrefs {
    /// A mouse wheel zooms the canvas; otherwise it pans and ⌘ / Ctrl zooms.
    pub wheel_zooms: bool,
    /// Turning the wheel up zooms out.
    pub invert_wheel_zoom: bool,
    /// Pixels an arrow key moves the selection, and with Shift held.
    pub nudge_px: u16,
    pub nudge_large_px: u16,
    pub chat_text_size: ChatTextSize,
    pub agent_cursor_size: AgentCursorSize,
    pub agent_cursor_name: bool,
    /// Panels and layers slide into place instead of jumping.
    pub animations: bool,
    /// Light or dark follows the operating system.
    pub theme_follows_system: bool,
}

impl Default for EditorPrefs {
    fn default() -> Self {
        Self {
            wheel_zooms: false,
            invert_wheel_zoom: false,
            nudge_px: 1,
            nudge_large_px: 10,
            chat_text_size: ChatTextSize::default(),
            agent_cursor_size: AgentCursorSize::default(),
            agent_cursor_name: true,
            animations: true,
            theme_follows_system: false,
        }
    }
}

impl EditorPrefs {
    /// How far an arrow key moves the selection.
    pub fn nudge(&self, shift: bool) -> f32 {
        f32::from(if shift {
            self.nudge_large_px
        } else {
            self.nudge_px
        })
    }

    pub fn is_on(&self, switch: EditorSwitch) -> bool {
        match switch {
            EditorSwitch::Animations => self.animations,
            EditorSwitch::WheelZooms => self.wheel_zooms,
            EditorSwitch::InvertWheelZoom => self.invert_wheel_zoom,
            EditorSwitch::AgentCursorName => self.agent_cursor_name,
        }
    }

    pub fn toggle(&mut self, switch: EditorSwitch) {
        let value = match switch {
            EditorSwitch::Animations => &mut self.animations,
            EditorSwitch::WheelZooms => &mut self.wheel_zooms,
            EditorSwitch::InvertWheelZoom => &mut self.invert_wheel_zoom,
            EditorSwitch::AgentCursorName => &mut self.agent_cursor_name,
        };
        *value = !*value;
    }

    /// Set one of the two steps from a typed number; anything outside
    /// 1 ..= [`MAX_NUDGE_PX`] is pulled into it, and no number keeps the step.
    pub fn set_nudge_text(&mut self, large: bool, text: &str) {
        let Ok(step) = text.trim().parse::<u32>() else {
            return;
        };
        let step = step.clamp(1, u32::from(MAX_NUDGE_PX)) as u16;
        if large {
            self.nudge_large_px = step;
        } else {
            self.nudge_px = step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nudge_step_stays_usable_whatever_is_typed() {
        let mut prefs = EditorPrefs::default();
        assert_eq!((prefs.nudge(false), prefs.nudge(true)), (1.0, 10.0));
        for (text, step) in [("8", 8), ("0", 1), ("99999", 1000), ("", 1000), ("x", 1000)] {
            prefs.set_nudge_text(true, text);
            assert_eq!(prefs.nudge_large_px, step, "{text:?}");
        }
        assert_eq!(prefs.nudge_px, 1, "the other step is left alone");
    }

    #[test]
    fn size_ids_round_trip() {
        for size in ChatTextSize::ALL {
            assert_eq!(ChatTextSize::from_id(size.id()), Some(size));
        }
        for size in AgentCursorSize::ALL {
            assert_eq!(AgentCursorSize::from_id(size.id()), Some(size));
        }
    }
}
