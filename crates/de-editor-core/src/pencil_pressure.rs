//! Pointer pressure of a Pencil stroke as a width profile (#389).
//!
//! The Pencil records the pressure a pen reports at each sample; on
//! release the samples become a custom [`StrokeWidthProfile`] along the
//! stroke, so a firm press draws wide and a light one thin. A pointer
//! that reports no pressure (a mouse) records `1` everywhere, which is
//! no variation and writes no profile.

use crate::fills::custom_width_profile;
use jian_ops_schema::style::StrokeWidthProfile;

/// Width factor of a zero-pressure sample, as a multiple of the stroke
/// thickness: a feather touch still leaves a mark.
pub const PRESSURE_MIN_FACTOR: f32 = 0.25;
/// What full pressure adds on top of [`PRESSURE_MIN_FACTOR`].
pub const PRESSURE_SPAN: f32 = 3.0;
/// Pressure swings smaller than this are noise, not a drawn profile.
const MIN_VARIATION: f32 = 0.05;
/// Width stops written for one stroke (the schema keeps at most 32).
const MAX_STOPS: usize = 12;
/// Samples averaged on each side of one when smoothing the readings.
const SMOOTH_RADIUS: usize = 2;

/// The width factor a pressure reading (`0..=1`) draws at.
pub fn pressure_factor(pressure: f32) -> f32 {
    PRESSURE_MIN_FACTOR + PRESSURE_SPAN * pressure.clamp(0.0, 1.0)
}

/// The profile of a stroke through `points` whose samples read
/// `pressure` (one per point), or `None` when the pressure never varies
/// (a mouse, or a pen held at one pressure) or the input is unusable.
pub fn profile_from_pressure(
    points: &[(f64, f64)],
    pressure: &[f32],
) -> Option<StrokeWidthProfile> {
    if points.len() < 2 || points.len() != pressure.len() {
        return None;
    }
    let (low, high) = pressure
        .iter()
        .filter(|p| p.is_finite())
        .fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let spread = high - low;
    if spread.is_nan() || spread < MIN_VARIATION {
        return None;
    }
    let mut at = Vec::with_capacity(points.len());
    let mut length = 0.0;
    at.push(0.0);
    for pair in points.windows(2) {
        length += (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
        at.push(length);
    }
    if length <= f64::EPSILON {
        return None;
    }
    let smooth = smoothed(pressure);
    let stops = points.len().min(MAX_STOPS);
    let stops: Vec<(f32, f32)> = (0..stops)
        .map(|k| {
            let t = k as f64 / (stops - 1) as f64;
            (t as f32, pressure_factor(sample(&at, &smooth, t * length)))
        })
        .collect();
    custom_width_profile(&stops)
}

/// A moving average of the readings, so one jittery sample does not
/// become a bump in the stroke.
fn smoothed(pressure: &[f32]) -> Vec<f32> {
    (0..pressure.len())
        .map(|i| {
            let from = i.saturating_sub(SMOOTH_RADIUS);
            let to = (i + SMOOTH_RADIUS + 1).min(pressure.len());
            let window = &pressure[from..to];
            window.iter().sum::<f32>() / window.len() as f32
        })
        .collect()
}

/// The reading at arc length `s`, interpolated between samples.
fn sample(at: &[f64], values: &[f32], s: f64) -> f32 {
    let upper = at.partition_point(|a| *a < s).min(at.len() - 1);
    if upper == 0 {
        return values[0];
    }
    let (a0, a1) = (at[upper - 1], at[upper]);
    let span = a1 - a0;
    if span <= f64::EPSILON {
        return values[upper];
    }
    let f = ((s - a0) / span).clamp(0.0, 1.0) as f32;
    values[upper - 1] + (values[upper] - values[upper - 1]) * f
}

#[cfg(test)]
#[path = "pencil_pressure_tests.rs"]
mod tests;
