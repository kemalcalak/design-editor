//! The property panel's session state that is not a floating menu (#402):
//! which optional rows and sections are unfolded, and the panel's width
//! following the density.

use super::EditorUiState;
use crate::chrome_metrics::ChromeDensity;

/// Unfolded parts of the property panel. App-wide, not per node, so
/// stepping through a selection keeps the rows the user asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InspectorSections {
    /// Appearance shows its blend, mask and smoothing rows. They also show
    /// by themselves on a node that uses one of them.
    pub appearance_more: bool,
    /// The Code section shows its framework chips.
    pub code: bool,
    /// The label under the pointer that was painted cut, by its place in the
    /// last paint; its whole text shows as a tooltip.
    pub cut_label_hover: Option<usize>,
}

impl EditorUiState {
    /// Switch the chrome's density. The property panel's default width is
    /// part of a density, so a panel the user never resized follows it; one
    /// they dragged keeps the width they gave it.
    pub fn set_chrome_density(&mut self, density: ChromeDensity) {
        let default = self.chrome_density.metrics().inspector_width;
        if (self.property_panel_width - default).abs() < 0.5 {
            self.property_panel_width = density.metrics().inspector_width;
        }
        self.chrome_density = density;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_width_follows_the_density_and_a_dragged_one_stays() {
        let mut ui = EditorUiState::default();
        ui.set_chrome_density(ChromeDensity::Compact);
        assert_eq!(ui.property_panel_width, 232.0);
        ui.set_chrome_density(ChromeDensity::Comfortable);
        assert_eq!(ui.property_panel_width, 272.0);
        ui.property_panel_width = 320.0;
        ui.set_chrome_density(ChromeDensity::Compact);
        assert_eq!(ui.property_panel_width, 320.0);
    }
}
