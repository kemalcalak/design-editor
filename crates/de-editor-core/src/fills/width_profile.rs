//! Width profiles of a stroke (#389): the presets the Stroke section
//! offers, and the write that keeps a stored profile canonical.

use jian_ops_schema::style::{StrokeWidthPoint, StrokeWidthPreset, StrokeWidthProfile};

/// The profiles the Stroke section's dropdown lists. `Custom` is shown
/// for a profile with its own width points and cannot be picked (points
/// come from the vector edit handles, an import or MCP).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidthProfileChoice {
    Uniform,
    TaperStart,
    TaperEnd,
    TaperBoth,
    Custom,
}

impl WidthProfileChoice {
    /// The choices a click can write, in menu order.
    pub const PICKABLE: [WidthProfileChoice; 4] = [
        Self::Uniform,
        Self::TaperStart,
        Self::TaperEnd,
        Self::TaperBoth,
    ];

    /// The profile this choice writes (`None` = uniform, no profile).
    pub fn profile(self) -> Option<StrokeWidthProfile> {
        let preset = match self {
            Self::Uniform => return None,
            Self::TaperStart => StrokeWidthPreset::TaperStart,
            Self::TaperEnd => StrokeWidthPreset::TaperEnd,
            Self::TaperBoth => StrokeWidthPreset::TaperBoth,
            Self::Custom => return None,
        };
        Some(StrokeWidthProfile {
            preset,
            points: None,
        })
    }

    /// What a stored profile shows as: no profile, a uniform preset and a
    /// custom profile whose points all read `1` are uniform.
    pub fn of(profile: Option<&StrokeWidthProfile>) -> Self {
        let Some(profile) = profile else {
            return Self::Uniform;
        };
        if profile.stops().is_empty() {
            return Self::Uniform;
        }
        match profile.preset {
            StrokeWidthPreset::Uniform => Self::Uniform,
            StrokeWidthPreset::TaperStart => Self::TaperStart,
            StrokeWidthPreset::TaperEnd => Self::TaperEnd,
            StrokeWidthPreset::TaperBoth => Self::TaperBoth,
            StrokeWidthPreset::Custom => Self::Custom,
        }
    }
}

/// The profile as it is stored: `None` when it describes a uniform
/// stroke, a named preset without points, and a custom profile as its
/// canonical stops (sorted, clamped, at most 32).
pub fn canonical_width_profile(profile: StrokeWidthProfile) -> Option<StrokeWidthProfile> {
    let stops = profile.stops();
    if stops.is_empty() {
        return None;
    }
    match profile.preset {
        StrokeWidthPreset::Uniform => None,
        StrokeWidthPreset::Custom => Some(StrokeWidthProfile {
            preset: StrokeWidthPreset::Custom,
            points: Some(stops),
        }),
        preset => Some(StrokeWidthProfile {
            preset,
            points: None,
        }),
    }
}

/// The mean width factor of a profile along the whole stroke (`1` =
/// the stroke thickness): the integral of the piecewise-linear profile
/// over `t = 0..=1`, held flat beyond the first and last stop. Uniform
/// reads `1`. Exporters whose stroke has one width use it.
pub fn mean_width_factor(profile: &StrokeWidthProfile) -> f32 {
    use jian_ops_schema::style::width_at;
    let stops = profile.stops();
    if stops.is_empty() {
        return 1.0;
    }
    const SAMPLES: usize = 512;
    let sum: f32 = (0..SAMPLES)
        .map(|i| width_at(&stops, (i as f32 + 0.5) / SAMPLES as f32))
        .sum();
    sum / SAMPLES as f32
}

/// A custom profile through `points` (position `0..=1`, width as a
/// multiple of the stroke thickness).
pub fn custom_width_profile(points: &[(f32, f32)]) -> Option<StrokeWidthProfile> {
    canonical_width_profile(StrokeWidthProfile {
        preset: StrokeWidthPreset::Custom,
        points: Some(
            points
                .iter()
                .map(|&(t, width)| StrokeWidthPoint { t, width })
                .collect(),
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mean_factor_integrates_the_profile() {
        let mean = |choice: WidthProfileChoice| mean_width_factor(&choice.profile().unwrap());
        assert!((mean(WidthProfileChoice::TaperEnd) - 0.5).abs() < 0.01);
        assert!((mean(WidthProfileChoice::TaperStart) - 0.5).abs() < 0.01);
        assert!((mean(WidthProfileChoice::TaperBoth) - 0.5).abs() < 0.01);
        // Held flat past the stops: 2 until 0.5, falling to 0 at 1.
        let held = custom_width_profile(&[(0.5, 2.0), (1.0, 0.0)]).unwrap();
        assert!((mean_width_factor(&held) - 1.5).abs() < 0.01);
    }

    #[test]
    fn presets_round_trip_through_their_choice() {
        for choice in WidthProfileChoice::PICKABLE {
            assert_eq!(WidthProfileChoice::of(choice.profile().as_ref()), choice);
        }
    }

    #[test]
    fn uniform_and_all_one_custom_profiles_store_nothing() {
        let uniform = StrokeWidthProfile {
            preset: StrokeWidthPreset::Uniform,
            points: None,
        };
        assert_eq!(canonical_width_profile(uniform), None);
        assert_eq!(custom_width_profile(&[(0.0, 1.0), (1.0, 1.0)]), None);
    }

    #[test]
    fn a_custom_profile_is_stored_sorted_and_clamped() {
        let profile =
            custom_width_profile(&[(1.5, 40.0), (0.0, 0.5), (f32::NAN, 2.0)]).expect("profile");
        let points = profile.points.clone().expect("points");
        assert_eq!(points.len(), 2);
        assert_eq!((points[0].t, points[0].width), (0.0, 0.5));
        assert_eq!((points[1].t, points[1].width), (1.0, 16.0));
        assert_eq!(
            WidthProfileChoice::of(Some(&profile)),
            WidthProfileChoice::Custom
        );
    }
}
