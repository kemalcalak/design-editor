//! Cross-launch UI preferences (`~/.design-editor/ui.json`) — small,
//! non-secret editor chrome choices that should survive a restart.

use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::editor_prefs::{AgentCursorSize, ChatTextSize, EditorPrefs};
use de_editor_core::{EditorState, PencilCursorStyle, PencilSmoothing};

const FILE: &str = "ui.json";

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct UiPrefs {
    #[serde(default, deserialize_with = "text")]
    pencil_cursor: Option<String>,
    /// Pencil tool smoothing level (#88).
    #[serde(default, deserialize_with = "text")]
    pencil_smoothing: Option<String>,
    /// "Live pages": selected browser nodes stream (#324).
    #[serde(default, deserialize_with = "switch")]
    live_pages: Option<bool>,
    /// View ▸ Pixel grid (#399).
    #[serde(default, deserialize_with = "switch")]
    pixel_grid: Option<bool>,
    /// View ▸ Snap to pixel grid (#387 / #399).
    #[serde(default, deserialize_with = "switch")]
    snap_pixel_grid: Option<bool>,
    /// Chrome density id (#402).
    #[serde(default, deserialize_with = "text")]
    chrome_density: Option<String>,
    /// The left panel as the user left it (#402).
    #[serde(default, deserialize_with = "switch")]
    left_panel_open: Option<bool>,
    #[serde(default, deserialize_with = "points")]
    left_panel_width: Option<u32>,
    /// The General page's small preferences (#402), by name.
    #[serde(default)]
    editor: serde_json::Value,
}

/// [`EditorPrefs`] as the file writes them.
fn editor_to_json(prefs: &EditorPrefs) -> serde_json::Value {
    serde_json::json!({
        "wheel_zooms": prefs.wheel_zooms,
        "invert_wheel_zoom": prefs.invert_wheel_zoom,
        "nudge_px": prefs.nudge_px,
        "nudge_large_px": prefs.nudge_large_px,
        "chat_text_size": prefs.chat_text_size.id(),
        "agent_cursor_size": prefs.agent_cursor_size.id(),
        "agent_cursor_name": prefs.agent_cursor_name,
        "animations": prefs.animations,
        "theme_follows_system": prefs.theme_follows_system,
    })
}

/// The defaults with whatever `saved` states readably on top: one odd value
/// costs only itself.
fn editor_from_json(saved: &serde_json::Value) -> EditorPrefs {
    let mut prefs = EditorPrefs::default();
    for (key, value) in [
        ("wheel_zooms", &mut prefs.wheel_zooms),
        ("invert_wheel_zoom", &mut prefs.invert_wheel_zoom),
        ("agent_cursor_name", &mut prefs.agent_cursor_name),
        ("animations", &mut prefs.animations),
        ("theme_follows_system", &mut prefs.theme_follows_system),
    ] {
        if let Some(on) = saved.get(key).and_then(serde_json::Value::as_bool) {
            *value = on;
        }
    }
    for (key, large) in [("nudge_px", false), ("nudge_large_px", true)] {
        if let Some(step) = saved.get(key).and_then(serde_json::Value::as_u64) {
            prefs.set_nudge_text(large, &step.to_string());
        }
    }
    let id = |key: &str| saved.get(key).and_then(serde_json::Value::as_str);
    if let Some(size) = id("agent_cursor_size").and_then(AgentCursorSize::from_id) {
        prefs.agent_cursor_size = size;
    }
    if let Some(size) = id("chat_text_size").and_then(ChatTextSize::from_id) {
        prefs.chat_text_size = size;
    }
    prefs
}

/// Whole points, a text and a switch, each from any JSON value. A typed field
/// would make one odd value reject the whole file, and the next save would
/// write defaults over every other preference.
fn points<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<u32>, D::Error> {
    let value: serde_json::Value = serde::Deserialize::deserialize(value)?;
    let number = value.as_f64().filter(|number| number.is_finite());
    Ok(number.map(|number| number.round() as u32))
}

fn text<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<String>, D::Error> {
    let value: serde_json::Value = serde::Deserialize::deserialize(value)?;
    Ok(value.as_str().map(str::to_string))
}

fn switch<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<bool>, D::Error> {
    let value: serde_json::Value = serde::Deserialize::deserialize(value)?;
    Ok(value.as_bool())
}

/// The preferences this file carries, as the editor holds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UiPrefValues {
    /// The AI generation overlay's cursor silhouette (not the Pencil tool).
    pub(crate) pencil_cursor: PencilCursorStyle,
    pub(crate) pencil_smoothing: PencilSmoothing,
    pub(crate) live_pages: bool,
    pub(crate) pixel_grid: bool,
    pub(crate) snap_pixel_grid: bool,
    pub(crate) chrome_density: ChromeDensity,
    pub(crate) left_panel_open: bool,
    /// Whole points, so the preferences stay comparable.
    pub(crate) left_panel_width: u32,
    pub(crate) editor: EditorPrefs,
}

impl UiPrefValues {
    pub(crate) fn of(state: &EditorState) -> Self {
        let ui = &state.editor_ui;
        Self {
            pencil_cursor: ui.pencil_cursor_style,
            pencil_smoothing: ui.pencil_smoothing,
            live_pages: ui.browser_live.live_pages(),
            pixel_grid: !ui.canvas_view.pixel_grid_hidden,
            snap_pixel_grid: !state.ui.pixel_grid_snap_off,
            chrome_density: ui.chrome_density,
            left_panel_open: ui.left_panel_preferred_open,
            left_panel_width: ui.layer_panel_width.round() as u32,
            editor: ui.prefs,
        }
    }
}

/// Saved values; a field missing from the file (or an unknown id) is
/// `None`, so the caller keeps its default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct LoadedUiPrefs {
    pub(crate) pencil_cursor: Option<PencilCursorStyle>,
    pub(crate) pencil_smoothing: Option<PencilSmoothing>,
    pub(crate) live_pages: Option<bool>,
    pub(crate) pixel_grid: Option<bool>,
    pub(crate) snap_pixel_grid: Option<bool>,
    pub(crate) chrome_density: Option<ChromeDensity>,
    pub(crate) left_panel_open: Option<bool>,
    pub(crate) left_panel_width: Option<u32>,
    pub(crate) editor: Option<EditorPrefs>,
}

impl LoadedUiPrefs {
    /// Put the saved choices on `state`; what the file lacks keeps its value.
    pub(crate) fn apply(self, state: &mut EditorState) {
        let ui = &mut state.editor_ui;
        if let Some(style) = self.pencil_cursor {
            ui.pencil_cursor_style = style;
        }
        if let Some(level) = self.pencil_smoothing {
            ui.pencil_smoothing = level;
        }
        if let Some(on) = self.live_pages {
            ui.browser_live.set_live_pages(on);
        }
        if let Some(on) = self.pixel_grid {
            ui.canvas_view.pixel_grid_hidden = !on;
        }
        if let Some(density) = self.chrome_density {
            ui.set_chrome_density(density);
        }
        if let Some(open) = self.left_panel_open {
            ui.sidebar_open = open;
            ui.left_panel_preferred_open = open;
        }
        if let Some(width) = self.left_panel_width {
            // Clamped like a drag: a hand-edited file cannot lose the panel.
            ui.set_layer_panel_width(width as f32);
        }
        if let Some(prefs) = self.editor {
            ui.prefs = prefs;
        }
        if let Some(on) = self.snap_pixel_grid {
            state.ui.pixel_grid_snap_off = !on;
        }
    }
}

impl From<UiPrefValues> for UiPrefs {
    fn from(values: UiPrefValues) -> Self {
        Self {
            pencil_cursor: Some(values.pencil_cursor.id().to_string()),
            pencil_smoothing: Some(values.pencil_smoothing.id().to_string()),
            live_pages: Some(values.live_pages),
            pixel_grid: Some(values.pixel_grid),
            snap_pixel_grid: Some(values.snap_pixel_grid),
            chrome_density: Some(values.chrome_density.id().to_string()),
            left_panel_open: Some(values.left_panel_open),
            left_panel_width: Some(values.left_panel_width),
            editor: editor_to_json(&values.editor),
        }
    }
}

pub(crate) fn save_ui_prefs(values: UiPrefValues) {
    crate::test_config_root::guard_user_config();
    let value = UiPrefs::from(values);
    if let Err(err) = de_config_store::write_json(FILE, &value) {
        eprintln!("[ui-prefs] write failed: {err}");
    }
}

/// The saved preferences ([`LoadedUiPrefs`]).
pub(crate) fn load_ui_prefs() -> LoadedUiPrefs {
    crate::test_config_root::guard_user_config();
    let Some(value) = de_config_store::read_json::<UiPrefs>(FILE).ok().flatten() else {
        return LoadedUiPrefs::default();
    };
    value.into()
}

impl From<UiPrefs> for LoadedUiPrefs {
    fn from(value: UiPrefs) -> Self {
        Self {
            pencil_cursor: value
                .pencil_cursor
                .as_deref()
                .and_then(PencilCursorStyle::from_id),
            pencil_smoothing: value
                .pencil_smoothing
                .as_deref()
                .and_then(PencilSmoothing::from_id),
            live_pages: value.live_pages,
            pixel_grid: value.pixel_grid,
            snap_pixel_grid: value.snap_pixel_grid,
            chrome_density: value
                .chrome_density
                .as_deref()
                .and_then(ChromeDensity::from_id),
            left_panel_open: value.left_panel_open,
            left_panel_width: value.left_panel_width,
            editor: value
                .editor
                .is_object()
                .then(|| editor_from_json(&value.editor)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every field away from its default.
    fn other_editor_prefs() -> EditorPrefs {
        EditorPrefs {
            wheel_zooms: true,
            invert_wheel_zoom: true,
            nudge_px: 4,
            nudge_large_px: 32,
            chat_text_size: ChatTextSize::Medium,
            agent_cursor_size: AgentCursorSize::Large,
            agent_cursor_name: false,
            animations: false,
            theme_follows_system: true,
        }
    }

    #[test]
    fn style_ids_round_trip() {
        for style in PencilCursorStyle::ALL {
            assert_eq!(PencilCursorStyle::from_id(style.id()), Some(style));
        }
        for level in PencilSmoothing::ALL {
            assert_eq!(PencilSmoothing::from_id(level.id()), Some(level));
        }
    }

    #[test]
    fn a_file_from_before_the_pencil_tool_still_reads() {
        let old: UiPrefs = serde_json::from_str(r#"{"pencil_cursor":"chubby"}"#).unwrap();
        assert_eq!(old.pencil_cursor.as_deref(), Some("chubby"));
        assert_eq!(old.pencil_smoothing, None);
        assert_eq!(old.live_pages, None, "live pages keep their default (on)");
        assert_eq!(
            old.pixel_grid, None,
            "the pixel grid keeps its default (on)"
        );
        assert_eq!(old.snap_pixel_grid, None);
        let old = LoadedUiPrefs::from(old);
        assert_eq!(old.chrome_density, None, "never chosen");
        let mut state = EditorState::default();
        old.apply(&mut state);
        assert_eq!(state.editor_ui.chrome_density, ChromeDensity::Compact);
        assert!(!state.editor_ui.sidebar_open, "no saved choice: shut");
        assert_eq!(state.editor_ui.layer_panel_width, 288.0);
    }

    #[test]
    fn a_saved_comfortable_density_survives_the_compact_default() {
        let read: UiPrefs = serde_json::from_str(r#"{"chrome_density":"comfortable"}"#).unwrap();
        let mut state = EditorState::default();
        LoadedUiPrefs::from(read).apply(&mut state);
        assert_eq!(state.editor_ui.chrome_density, ChromeDensity::Comfortable);
        assert_eq!(state.editor_ui.property_panel_width, 272.0);
    }

    #[test]
    fn a_saved_left_panel_wins_and_its_width_stays_usable() {
        for (saved, width) in [(360, 360.0), (3, 240.0), (9_000, 440.0)] {
            let file = format!(r#"{{"left_panel_open":true,"left_panel_width":{saved}}}"#);
            let read: UiPrefs = serde_json::from_str(&file).unwrap();
            let mut state = EditorState::default();
            LoadedUiPrefs::from(read).apply(&mut state);
            assert!(state.editor_ui.sidebar_open);
            assert_eq!(state.editor_ui.layer_panel_width, width);
        }
    }

    #[test]
    fn an_odd_editor_preference_costs_only_itself() {
        let file = r#"{"live_pages":false,"editor":{"wheel_zooms":"yes","nudge_px":-4,
            "nudge_large_px":25,"agent_cursor_size":"huge","chat_text_size":7,"animations":false}}"#;
        let read: UiPrefs = serde_json::from_str(file).unwrap();
        let read = LoadedUiPrefs::from(read);
        assert_eq!(read.live_pages, Some(false));
        let expected = EditorPrefs {
            nudge_large_px: 25,
            animations: false,
            ..Default::default()
        };
        assert_eq!(read.editor, Some(expected));
        let odd: UiPrefs = serde_json::from_str(r#"{"editor":7}"#).unwrap();
        assert_eq!(LoadedUiPrefs::from(odd).editor, None);
    }

    /// One odd value must not cost the user every other preference.
    #[test]
    fn an_odd_panel_width_leaves_the_other_preferences_alone() {
        for (saved, width) in [
            ("288.5", 289.0),
            ("-3", 240.0),
            ("\"300\"", 288.0),
            ("null", 288.0),
            ("[300]", 288.0),
        ] {
            let file = format!(
                r#"{{"left_panel_width":{saved},"live_pages":false,"chrome_density":"compact"}}"#
            );
            let read: UiPrefs = serde_json::from_str(&file).expect(saved);
            let read = LoadedUiPrefs::from(read);
            assert_eq!(read.live_pages, Some(false), "{saved}");
            assert_eq!(read.chrome_density, Some(ChromeDensity::Compact));
            let mut state = EditorState::default();
            read.apply(&mut state);
            assert_eq!(state.editor_ui.layer_panel_width, width, "{saved}");
        }
    }

    /// Only the user's own toggle is their choice: a panel the app opened to
    /// show a run stays out of the file, also after another document opens.
    #[test]
    fn a_panel_the_app_opened_is_not_the_users_choice() {
        let mut state = EditorState::default();
        state.editor_ui.open_workspace_for_generation(
            Default::default(),
            "a landing page",
            Default::default(),
            1,
            0,
            None,
        );
        assert!(state.editor_ui.sidebar_open);
        assert!(!UiPrefValues::of(&state).left_panel_open);
        let mut next = EditorState::default();
        de_host_services::doc_io::preserve_app_preferences(&state, &mut next);
        assert!(!UiPrefValues::of(&next).left_panel_open);

        for open in [false, true] {
            state.editor_ui.toggle_panel_animated(0);
            assert_eq!(UiPrefValues::of(&state).left_panel_open, open);
        }
    }

    #[test]
    fn every_preference_survives_a_save_and_a_load() {
        for density in ChromeDensity::ALL {
            let values = UiPrefValues {
                pencil_cursor: PencilCursorStyle::Chubby,
                pencil_smoothing: PencilSmoothing::Smooth,
                live_pages: false,
                pixel_grid: false,
                snap_pixel_grid: true,
                chrome_density: density,
                left_panel_open: true,
                left_panel_width: 344,
                editor: other_editor_prefs(),
            };
            let file = serde_json::to_string(&UiPrefs::from(values)).unwrap();
            let read: UiPrefs = serde_json::from_str(&file).unwrap();
            assert_eq!(
                LoadedUiPrefs::from(read),
                LoadedUiPrefs {
                    pencil_cursor: Some(values.pencil_cursor),
                    pencil_smoothing: Some(values.pencil_smoothing),
                    live_pages: Some(false),
                    pixel_grid: Some(false),
                    snap_pixel_grid: Some(true),
                    chrome_density: Some(density),
                    left_panel_open: Some(true),
                    left_panel_width: Some(344),
                    editor: Some(other_editor_prefs()),
                }
            );
        }
    }

    /// Open, New, templates and recents all build a fresh state and carry
    /// the preferences over; the next frame saves what it then sees.
    #[test]
    fn every_saved_preference_survives_opening_another_document() {
        let defaults = UiPrefValues::of(&EditorState::default());
        let density = match defaults.chrome_density {
            ChromeDensity::Compact => ChromeDensity::Comfortable,
            ChromeDensity::Comfortable => ChromeDensity::Compact,
        };
        let chosen = LoadedUiPrefs {
            pencil_cursor: PencilCursorStyle::ALL
                .into_iter()
                .find(|style| *style != defaults.pencil_cursor),
            pencil_smoothing: PencilSmoothing::ALL
                .into_iter()
                .find(|level| *level != defaults.pencil_smoothing),
            live_pages: Some(!defaults.live_pages),
            pixel_grid: Some(!defaults.pixel_grid),
            snap_pixel_grid: Some(!defaults.snap_pixel_grid),
            chrome_density: Some(density),
            left_panel_open: Some(!defaults.left_panel_open),
            left_panel_width: Some(defaults.left_panel_width + 40),
            editor: Some(other_editor_prefs()),
        };
        let mut previous = EditorState::default();
        chosen.apply(&mut previous);
        let saved = UiPrefValues::of(&previous);
        // Destructured in full, so a new preference has to join this check:
        // one left at its default would pass without being carried.
        let UiPrefValues {
            pencil_cursor,
            pencil_smoothing,
            live_pages,
            pixel_grid,
            snap_pixel_grid,
            chrome_density,
            left_panel_open,
            left_panel_width,
            editor,
        } = saved;
        assert_ne!(pencil_cursor, defaults.pencil_cursor);
        assert_ne!(pencil_smoothing, defaults.pencil_smoothing);
        assert_ne!(live_pages, defaults.live_pages);
        assert_ne!(pixel_grid, defaults.pixel_grid);
        assert_ne!(snap_pixel_grid, defaults.snap_pixel_grid);
        assert_ne!(chrome_density, defaults.chrome_density);
        assert_ne!(left_panel_open, defaults.left_panel_open);
        assert_ne!(left_panel_width, defaults.left_panel_width);
        assert_ne!(editor, defaults.editor);

        let mut next = EditorState::default();
        de_host_services::doc_io::preserve_app_preferences(&previous, &mut next);
        assert_eq!(UiPrefValues::of(&next), saved);
    }

    #[test]
    fn an_unknown_density_keeps_the_default() {
        let newer: UiPrefs = serde_json::from_str(r#"{"chrome_density":"cosy"}"#).unwrap();
        assert_eq!(LoadedUiPrefs::from(newer).chrome_density, None);
    }

    /// Any field of the wrong kind costs only itself.
    #[test]
    fn a_value_of_the_wrong_kind_keeps_the_rest_of_the_file() {
        let good = serde_json::to_value(UiPrefs::from(UiPrefValues::of(&EditorState::default())))
            .expect("plain data");
        let fields: Vec<String> = good.as_object().expect("fields").keys().cloned().collect();
        for field in &fields {
            for odd in [
                serde_json::json!(7),
                serde_json::json!("x"),
                serde_json::json!([true]),
            ] {
                let mut file = good.clone();
                file[field] = odd.clone();
                let read: Result<UiPrefs, _> = serde_json::from_value(file);
                let read = LoadedUiPrefs::from(read.unwrap_or_else(|e| panic!("{field}: {e}")));
                if field != "left_panel_open" {
                    assert_eq!(read.left_panel_open, Some(false), "{field}: {odd}");
                }
                if field != "chrome_density" {
                    assert_eq!(read.chrome_density, Some(ChromeDensity::Compact));
                }
            }
        }
    }

    #[test]
    fn the_chat_text_size_survives_a_restart() {
        for size in ChatTextSize::ALL {
            let mut state = EditorState::default();
            state.editor_ui.prefs.chat_text_size = size;
            let file = serde_json::to_string(&UiPrefs::from(UiPrefValues::of(&state))).unwrap();
            let read: UiPrefs = serde_json::from_str(&file).unwrap();
            let mut next = EditorState::default();
            LoadedUiPrefs::from(read).apply(&mut next);
            assert_eq!(next.editor_ui.prefs.chat_text_size, size);
        }
    }
}
