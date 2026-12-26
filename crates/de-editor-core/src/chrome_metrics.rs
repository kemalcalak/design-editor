//! Editor chrome sizes by density (#402): the one table the chrome reads
//! its spacing, row heights, type sizes, radii and panel widths from.
//!
//! [`ChromeDensity`] is the user's choice (Settings > General); each surface
//! moves onto [`ChromeMetrics`] in its own phase of the redesign: so far the
//! property panel's rows, the left panel and the composer. A size only one
//! density will ever have (a 16 px glyph, a popover's own width) stays with
//! its widget.

/// The left panel's default width. One value for both densities: the tabs,
/// the page list and the conversation are laid out for it (#402).
pub const LEFT_PANEL_WIDTH: f32 = 288.0;

/// The file pill and the action pill. One value for both densities: the
/// panels under them start on one line, whatever the density.
pub const CHROME_PILL_HEIGHT: f32 = 36.0;

/// How tightly the editor chrome is packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChromeDensity {
    /// The redesign's sizes.
    Compact,
    /// The sizes the editor had before the redesign. Still the default:
    /// Compact is only partly applied until every surface has moved.
    #[default]
    Comfortable,
}

impl ChromeDensity {
    /// In the order Settings lists them.
    pub const ALL: [ChromeDensity; 2] = [ChromeDensity::Compact, ChromeDensity::Comfortable];

    /// Stable id for persistence.
    pub fn id(self) -> &'static str {
        match self {
            ChromeDensity::Compact => "compact",
            ChromeDensity::Comfortable => "comfortable",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|density| density.id() == id)
    }

    pub const fn metrics(self) -> &'static ChromeMetrics {
        match self {
            ChromeDensity::Compact => &ChromeMetrics::COMPACT,
            ChromeDensity::Comfortable => &ChromeMetrics::COMFORTABLE,
        }
    }
}

/// Every density-dependent chrome size, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromeMetrics {
    /// The property panel's default width: the panel moves between the two
    /// with the density unless the user dragged it to a width of their own.
    pub inspector_width: f32,
    /// The pinned header band of a panel.
    pub panel_header_height: f32,
    pub panel_title_size: f32,
    /// The glyph before a panel title.
    pub panel_icon_size: f32,
    /// The quiet label beside a panel title (the selected node's kind).
    pub panel_caption_size: f32,
    /// Left and right inset of a panel's rows.
    pub panel_pad_x: f32,
    /// A section's title row, which its title and header buttons centre in.
    pub section_title_height: f32,
    /// From the top of a section to its first control. Past the title row, so
    /// a field label that opens the section does not touch the title.
    pub section_header_height: f32,
    /// From the pinned header to the first section.
    pub section_first_lead: f32,
    /// From a section's last row to the hairline under it.
    pub section_bottom: f32,
    /// The same under a section that shows its title only.
    pub section_collapsed_bottom: f32,
    /// From that hairline, which it includes, to the next section's title.
    pub section_lead: f32,
    /// Between two fields side by side.
    pub column_gap: f32,
    /// The name column of a row that names its control ("Title", "Size").
    pub label_column: f32,
    pub section_title_size: f32,
    /// Input fields, dropdowns, segmented rows.
    pub input_height: f32,
    pub input_radius: f32,
    /// The number fields of Position, Layout and Appearance: the band their
    /// label takes above them (0 keeps it inside the field), their height, and
    /// the space between two rows of them.
    pub field_label_height: f32,
    pub field_height: f32,
    pub field_row_gap: f32,
    /// The label column before a line end, the miter and the width profile.
    pub end_label_width: f32,
    /// From an input's edge to its label, and from the label to the value.
    pub input_pad: f32,
    pub input_label_gap: f32,
    /// The inline label inside an input ("X", "W").
    pub input_prefix_size: f32,
    /// Full-width button rows (Go to component, property and slot rows).
    pub button_row_height: f32,

    // The composer over the canvas.
    pub composer_width: f32,
    /// The composer while it is one line, not focused.
    pub composer_bar_height: f32,
    /// The composer while it has focus.
    pub composer_focus_width: f32,
    /// The draft, and the labels on its chips and buttons.
    pub composer_text_size: f32,
    pub composer_label_size: f32,
    /// The round add and send buttons.
    pub composer_control_size: f32,
    pub composer_chip_height: f32,
    /// The bar above a focused composer.
    pub composer_tabs_height: f32,
    /// The bar above it while an agent works.
    pub composer_run_width: f32,
    pub composer_run_height: f32,

    // The left panel (#402).
    pub panel_tab_row_height: f32,
    /// Icon tabs and the close button; the tab on show is as tall.
    pub panel_tab_size: f32,
    pub panel_tab_radius: f32,
    pub panel_tab_gap: f32,
    /// From the panel's edge to the first tab and to the close button.
    pub panel_tab_inset: f32,
    pub panel_tab_text_size: f32,
    pub panel_tab_icon_size: f32,
    /// Pages / Layers title rows.
    pub layer_section_header_height: f32,
    pub layer_section_title_size: f32,
    pub page_row_height: f32,
    pub layer_row_height: f32,
    /// Empty space between two rows' fills.
    pub layer_row_gap: f32,
    pub layer_row_radius: f32,
    pub layer_text_size: f32,
    /// A page's layer count.
    pub layer_count_size: f32,
    pub layer_icon_size: f32,
    pub layer_chevron_size: f32,
    pub layer_indent: f32,
    /// From a row's edge to a top-level row's chevron.
    pub layer_row_pad: f32,
    /// The Agent tab: the title row over the conversation.
    pub chat_header_height: f32,
    pub chat_title_size: f32,
    pub chat_header_button: f32,
    /// From the panel's side to the title.
    pub chat_title_pad: f32,
    /// From the title row to the first message.
    pub chat_body_gap: f32,
    /// From the docked composer to the panel's sides and bottom.
    pub chat_dock_margin: f32,
    /// Inside the dock, above the text box.
    pub chat_dock_pad_top: f32,
    /// From the dock's side to the text box, which adds 8 px of its own.
    pub chat_dock_text_inset: f32,
    /// From the send button to the dock's right side.
    pub chat_dock_end: f32,
    /// From the dock's top to its chips.
    pub chat_chip_inset: f32,
    pub chat_input_size: f32,
    /// The text box with one line in it.
    pub chat_input_height: f32,
    /// The row with "+", "@", the model and send, and the space under it.
    pub chat_control_row: f32,
    pub chat_control_bottom: f32,
    /// One step or tool call of a turn.
    pub chat_step_height: f32,

    // Floating canvas chrome. Both pills are [`CHROME_PILL_HEIGHT`] tall.
    /// The document's name in the file pill.
    pub pill_title_size: f32,
    /// The page's name beside it, and Export.
    pub pill_label_size: f32,
    /// The rail's buttons and the space around them.
    pub tool_button_size: f32,
    pub tool_rail_pad: f32,
    /// Glyphs on the rail and in the action pill.
    pub tool_icon_size: f32,
    /// A row of the menus the rail and the file pill open.
    pub tool_menu_row_height: f32,

    // Command palette.
    pub palette_width: f32,
    pub palette_input_height: f32,
    pub palette_input_size: f32,
    pub palette_row_height: f32,
    pub palette_group_height: f32,
    pub palette_row_size: f32,

    // Home.
    pub home_sidebar_width: f32,
    pub home_nav_row_height: f32,
    pub home_nav_row_gap: f32,
    pub home_text_size: f32,
    pub home_button_height: f32,

    // The surfaces below still read the Comfortable value as a constant in
    // both densities; each starts following the density when it is redesigned.

    // Settings.
    pub settings_width: f32,
    pub settings_height: f32,
    pub settings_nav_row_height: f32,
    /// A row with a label only.
    pub settings_row_height: f32,
    /// A row with a line of description under its label.
    pub settings_row_tall_height: f32,
    pub settings_row_label_size: f32,
}

impl ChromeMetrics {
    /// The tool rail, its hairline included.
    pub const fn tool_rail_width(&self) -> f32 {
        self.tool_button_size + self.tool_rail_pad * 2.0
    }

    /// The approved #402 design.
    pub const COMPACT: Self = Self {
        inspector_width: 232.0,
        panel_header_height: 38.0,
        panel_title_size: 12.5,
        panel_icon_size: 14.0,
        panel_caption_size: 11.0,
        panel_pad_x: 12.0,
        section_title_height: 20.0,
        section_header_height: 26.0,
        section_first_lead: 9.0,
        section_bottom: 11.0,
        section_collapsed_bottom: 9.0,
        section_lead: 10.0,
        column_gap: 6.0,
        label_column: 76.0,
        section_title_size: 11.5,
        input_height: 26.0,
        input_radius: 7.0,
        field_label_height: 0.0,
        field_height: 26.0,
        field_row_gap: 6.0,
        end_label_width: 52.0,
        input_pad: 8.0,
        input_label_gap: 6.0,
        input_prefix_size: 11.0,
        button_row_height: 26.0,
        panel_tab_row_height: 38.0,
        panel_tab_size: 28.0,
        panel_tab_radius: 7.0,
        panel_tab_gap: 2.0,
        panel_tab_inset: 5.0,
        panel_tab_text_size: 12.0,
        panel_tab_icon_size: 14.0,
        layer_section_header_height: 20.0,
        layer_section_title_size: 11.5,
        page_row_height: 27.0,
        layer_row_height: 27.0,
        layer_row_gap: 1.0,
        layer_row_radius: 6.0,
        layer_text_size: 12.0,
        layer_count_size: 11.0,
        layer_icon_size: 13.0,
        layer_chevron_size: 11.0,
        layer_indent: 14.0,
        layer_row_pad: 8.0,
        chat_header_height: 38.0,
        chat_title_size: 12.5,
        chat_header_button: 26.0,
        chat_title_pad: 14.0,
        chat_body_gap: 6.0,
        chat_dock_margin: 8.0,
        chat_dock_pad_top: 1.0,
        chat_dock_text_inset: 2.0,
        chat_dock_end: 7.0,
        chat_chip_inset: 9.0,
        chat_input_size: 13.0,
        chat_input_height: 34.0,
        chat_control_row: 35.0,
        chat_control_bottom: 7.0,
        chat_step_height: 22.0,
        composer_width: 420.0,
        composer_bar_height: 42.0,
        composer_focus_width: 560.0,
        composer_text_size: 13.0,
        composer_label_size: 12.0,
        composer_control_size: 28.0,
        composer_chip_height: 24.0,
        composer_tabs_height: 30.0,
        composer_run_width: 390.0,
        composer_run_height: 36.0,
        pill_title_size: 12.5,
        pill_label_size: 12.0,
        tool_button_size: 28.0,
        tool_rail_pad: 4.0,
        tool_icon_size: 15.0,
        tool_menu_row_height: 30.0,
        palette_width: 560.0,
        palette_input_height: 46.0,
        palette_input_size: 15.0,
        palette_row_height: 34.0,
        palette_group_height: 30.0,
        palette_row_size: 13.0,
        home_sidebar_width: 212.0,
        home_nav_row_height: 32.0,
        home_nav_row_gap: 2.0,
        home_text_size: 13.0,
        home_button_height: 30.0,
        settings_width: 900.0,
        settings_height: 700.0,
        settings_nav_row_height: 32.0,
        settings_row_height: 42.0,
        settings_row_tall_height: 52.0,
        settings_row_label_size: 13.0,
    };

    /// The sizes before the redesign; changing one changes the default UI.
    pub const COMFORTABLE: Self = Self {
        inspector_width: 272.0,
        panel_header_height: 46.0,
        panel_title_size: 14.0,
        panel_icon_size: 16.0,
        panel_caption_size: 12.0,
        panel_pad_x: 16.0,
        section_title_height: 24.0,
        section_header_height: 30.0,
        section_first_lead: 8.0,
        section_bottom: 12.0,
        section_collapsed_bottom: 8.0,
        section_lead: 8.0,
        column_gap: 8.0,
        label_column: 96.0,
        section_title_size: 13.0,
        input_height: 28.0,
        input_radius: 8.0,
        field_label_height: 20.0,
        field_height: 32.0,
        field_row_gap: 8.0,
        end_label_width: 56.0,
        input_pad: 10.0,
        input_label_gap: 8.0,
        input_prefix_size: 12.0,
        button_row_height: 30.0,
        panel_tab_row_height: 44.0,
        panel_tab_size: 30.0,
        panel_tab_radius: 8.0,
        panel_tab_gap: 2.0,
        panel_tab_inset: 8.0,
        panel_tab_text_size: 14.0,
        panel_tab_icon_size: 16.0,
        layer_section_header_height: 28.0,
        layer_section_title_size: 12.0,
        page_row_height: 32.0,
        layer_row_height: 28.0,
        layer_row_gap: 4.0,
        layer_row_radius: 8.0,
        layer_text_size: 13.0,
        layer_count_size: 12.0,
        layer_icon_size: 14.0,
        layer_chevron_size: 14.0,
        layer_indent: 12.0,
        layer_row_pad: 12.0,
        chat_header_height: 48.0,
        chat_title_size: 13.0,
        chat_header_button: 28.0,
        chat_title_pad: 16.0,
        chat_body_gap: 14.0,
        chat_dock_margin: 12.0,
        chat_dock_pad_top: 6.0,
        chat_dock_text_inset: 4.0,
        chat_dock_end: 12.0,
        chat_chip_inset: 10.0,
        chat_input_size: 14.0,
        chat_input_height: 56.0,
        chat_control_row: 40.0,
        chat_control_bottom: 8.0,
        chat_step_height: 30.0,
        composer_width: 520.0,
        composer_bar_height: 48.0,
        composer_focus_width: 640.0,
        composer_text_size: 14.0,
        composer_label_size: 13.0,
        composer_control_size: 32.0,
        composer_chip_height: 28.0,
        composer_tabs_height: 34.0,
        composer_run_width: 440.0,
        composer_run_height: 40.0,
        pill_title_size: 13.0,
        pill_label_size: 13.0,
        tool_button_size: 32.0,
        tool_rail_pad: 5.0,
        tool_icon_size: 16.0,
        tool_menu_row_height: 36.0,
        palette_width: 640.0,
        palette_input_height: 52.0,
        palette_input_size: 15.0,
        palette_row_height: 38.0,
        palette_group_height: 32.0,
        palette_row_size: 13.5,
        home_sidebar_width: 240.0,
        home_nav_row_height: 34.0,
        home_nav_row_gap: 2.0,
        home_text_size: 14.0,
        home_button_height: 34.0,
        settings_width: 960.0,
        settings_height: 760.0,
        settings_nav_row_height: 34.0,
        settings_row_height: 44.0,
        settings_row_tall_height: 54.0,
        settings_row_label_size: 14.0,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_and_an_unknown_one_is_none() {
        for density in ChromeDensity::ALL {
            assert_eq!(ChromeDensity::from_id(density.id()), Some(density));
        }
        assert_eq!(ChromeDensity::from_id("cosy"), None);
    }

    #[test]
    fn the_default_keeps_the_sizes_from_before_the_redesign() {
        assert_eq!(ChromeDensity::default(), ChromeDensity::Comfortable);
        let m = ChromeDensity::default().metrics();
        assert_eq!((m.inspector_width, m.panel_pad_x), (272.0, 16.0));
        assert_eq!(
            (
                m.panel_header_height,
                m.section_header_height,
                m.input_height
            ),
            (46.0, 30.0, 28.0)
        );
        assert_eq!((m.input_radius, m.button_row_height), (8.0, 30.0));
        assert_eq!(
            (
                m.panel_title_size,
                m.panel_caption_size,
                m.section_title_size,
                m.input_prefix_size
            ),
            (14.0, 12.0, 13.0, 12.0)
        );
    }

    #[test]
    fn compact_is_smaller_wherever_the_property_panel_follows_it() {
        let (c, l) = (ChromeMetrics::COMPACT, ChromeMetrics::COMFORTABLE);
        for (name, compact, comfortable) in [
            ("panel header", c.panel_header_height, l.panel_header_height),
            ("title", c.panel_title_size, l.panel_title_size),
            ("caption", c.panel_caption_size, l.panel_caption_size),
            ("pad", c.panel_pad_x, l.panel_pad_x),
            ("section", c.section_title_height, l.section_title_height),
            ("section title", c.section_title_size, l.section_title_size),
            ("input", c.input_height, l.input_height),
            ("radius", c.input_radius, l.input_radius),
            ("prefix", c.input_prefix_size, l.input_prefix_size),
            ("button row", c.button_row_height, l.button_row_height),
        ] {
            assert!(compact < comfortable, "{name}: {compact} vs {comfortable}");
        }
        // The approved type floor.
        assert!(c.input_prefix_size >= 11.0 && c.panel_caption_size >= 11.0);
    }
}
