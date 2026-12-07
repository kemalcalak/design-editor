//! Stroke *style* helpers: everything about a stroke beyond its colour
//! and widths — alignment (#90), caps, joins and dashes (#89).
//!
//! Every writer edits an existing stroke only: a node without one is
//! left alone (no invisible stroke is created just to carry a style),
//! and each returns whether the document changed.

use super::*;
use jian_ops_schema::style::{
    StrokeAlign, StrokeCap, StrokeEndCap, StrokeJoin, StrokeWidthProfile,
};

/// The node's stroke alignment, `None` when it has no stroke. An absent
/// `align` field reads as `Center`, which is how every renderer treats it.
pub fn node_stroke_align(node: &PenNode) -> Option<StrokeAlign> {
    node_stroke(node).map(|stroke| stroke.align.clone().unwrap_or(StrokeAlign::Center))
}

/// Write the alignment of an existing stroke. Returns `false` when the
/// node has no stroke or the alignment is already `align`.
pub fn set_stroke_align(node: &mut PenNode, align: StrokeAlign) -> bool {
    let Some(Some(stroke)) = node_stroke_mut(node) else {
        return false;
    };
    if stroke.align.as_ref().unwrap_or(&StrokeAlign::Center) == &align {
        return false;
    }
    stroke.align = Some(align);
    true
}

/// Dash presets the Stroke section offers. Lengths scale with the
/// stroke width so a preset reads the same at 1 px and at 8 px.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeDashPreset {
    Solid,
    /// `[4w, 4w]`.
    Dashed,
    /// `[0, 2w]` with round caps: a zero-length dash is a round dot.
    Dotted,
}

impl StrokeDashPreset {
    pub const ALL: [StrokeDashPreset; 3] = [Self::Solid, Self::Dashed, Self::Dotted];

    /// The pattern this preset writes for a stroke `width` px wide
    /// (`None` = solid).
    pub fn pattern(self, width: f32) -> Option<Vec<f32>> {
        let w = preset_unit(width);
        match self {
            Self::Solid => None,
            Self::Dashed => Some(vec![4.0 * w, 4.0 * w]),
            Self::Dotted => Some(vec![0.0, 2.0 * w]),
        }
    }

    /// The preset an authored pattern matches at `width`, `None` for a
    /// custom pattern (an import, an MCP write) no preset reproduces.
    pub fn matching(pattern: Option<&[f32]>, width: f32) -> Option<Self> {
        let pattern = pattern.filter(|p| !p.is_empty());
        Self::ALL
            .into_iter()
            .find(|preset| match (preset.pattern(width).as_deref(), pattern) {
                (None, None) => true,
                (Some(want), Some(have)) => {
                    want.len() == have.len()
                        && want.iter().zip(have).all(|(a, b)| (a - b).abs() < 0.01)
                }
                _ => false,
            })
    }
}

/// Preset lengths are multiples of the stroke width, floored at 1 px so
/// a hairline still gets a visible pattern.
fn preset_unit(width: f32) -> f32 {
    if width.is_finite() {
        width.max(1.0)
    } else {
        1.0
    }
}

/// The node's authored stroke cap / join / dash, `None` when it has no
/// stroke. Absent fields stay `None`: renderers keep their per-primitive
/// defaults for them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StrokeStyleFields {
    pub cap: Option<StrokeCap>,
    pub join: Option<StrokeJoin>,
    pub dash_pattern: Option<Vec<f32>>,
    pub dash_offset: Option<f32>,
    /// Per-end caps / arrowheads and miter limit (#389).
    pub stroke_start: Option<StrokeEndCap>,
    pub stroke_end: Option<StrokeEndCap>,
    pub miter_limit: Option<f32>,
    /// Width profile of a line or path stroke (#389).
    pub width_profile: Option<StrokeWidthProfile>,
}

pub fn node_stroke_style(node: &PenNode) -> Option<StrokeStyleFields> {
    node_stroke(node).map(|stroke| StrokeStyleFields {
        cap: stroke.cap.clone(),
        join: stroke.join.clone(),
        dash_pattern: stroke.dash_pattern.clone(),
        dash_offset: stroke.dash_offset,
        stroke_start: stroke.stroke_start,
        stroke_end: stroke.stroke_end,
        miter_limit: stroke.miter_limit,
        width_profile: stroke.width_profile.as_deref().cloned(),
    })
}

/// The render-side style (jian's `StrokeStyle`, carried on `SceneStroke`)
/// of a schema stroke's cap / join / dash. Unset fields stay unset, so a
/// plain stroke paints with the backends' defaults; a dash nothing can
/// draw reads as solid (`StrokeDash::new`).
pub fn render_stroke_style(
    cap: Option<&StrokeCap>,
    join: Option<&StrokeJoin>,
    dash_pattern: Option<&[f32]>,
    dash_offset: Option<f32>,
) -> jian_widgets::StrokeStyle {
    use jian_widgets::{StrokeCap as Cap, StrokeDash, StrokeJoin as Join};
    jian_widgets::StrokeStyle {
        miter_limit: None,
        start: None,
        end: None,
        cap: cap.map(|cap| match cap {
            StrokeCap::None => Cap::Butt,
            StrokeCap::Round => Cap::Round,
            StrokeCap::Square => Cap::Square,
        }),
        join: join.map(|join| match join {
            StrokeJoin::Miter => Join::Miter,
            StrokeJoin::Round => Join::Round,
            StrokeJoin::Bevel => Join::Bevel,
        }),
        dash: dash_pattern.and_then(|pattern| StrokeDash::new(pattern, dash_offset.unwrap_or(0.0))),
    }
}

/// [`render_stroke_style`] of a whole schema stroke, shape fields included.
pub fn pen_stroke_render_style(stroke: &PenStroke) -> jian_widgets::StrokeStyle {
    StrokeShape {
        start: stroke.stroke_start,
        end: stroke.stroke_end,
        miter_limit: stroke.miter_limit,
    }
    .apply(render_stroke_style(
        stroke.cap.as_ref(),
        stroke.join.as_ref(),
        stroke.dash_pattern.as_deref(),
        stroke.dash_offset,
    ))
}

/// A schema stroke's per-end caps and miter limit (#389), the shape
/// fields the render-side style carries beside cap / join / dash. A width
/// profile is not render style: it stays on the schema stroke and is
/// baked into geometry.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StrokeShape {
    pub start: Option<StrokeEndCap>,
    pub end: Option<StrokeEndCap>,
    pub miter_limit: Option<f32>,
}

impl StrokeShape {
    /// `style` with these ends and miter limit. A miter limit below 1 or
    /// not finite stays unset.
    pub fn apply(self, style: jian_widgets::StrokeStyle) -> jian_widgets::StrokeStyle {
        jian_widgets::StrokeStyle {
            start: self.start.map(render_stroke_end),
            end: self.end.map(render_stroke_end),
            miter_limit: self
                .miter_limit
                .filter(|limit| limit.is_finite() && *limit >= 1.0),
            ..style
        }
    }
}

/// The render-side end of a schema end cap.
pub fn render_stroke_end(cap: StrokeEndCap) -> jian_widgets::StrokeEnd {
    use jian_widgets::StrokeEnd as End;
    match cap {
        StrokeEndCap::None => End::None,
        StrokeEndCap::Round => End::Round,
        StrokeEndCap::Square => End::Square,
        StrokeEndCap::LineArrow => End::LineArrow,
        StrokeEndCap::TriangleArrow => End::TriangleArrow,
        StrokeEndCap::ReversedTriangle => End::ReversedTriangle,
        StrokeEndCap::Circle => End::Circle,
        StrokeEndCap::Diamond => End::Diamond,
    }
}

/// A partial write of a stroke's cap / join / dash. `None` fields are
/// left untouched; an empty `dash_pattern` clears the dash (solid).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StrokeStyleWrite {
    pub cap: Option<StrokeCap>,
    pub join: Option<StrokeJoin>,
    pub dash_pattern: Option<Vec<f32>>,
    pub dash_offset: Option<f32>,
    /// What the start / end of an open stroke draws (#389): `Some(None)`
    /// unsets the end, so it falls back to `cap` again.
    pub stroke_start: Option<Option<StrokeEndCap>>,
    pub stroke_end: Option<Option<StrokeEndCap>>,
    /// Miter limit, a multiple of the stroke width (`>= 1`; 4 is the SVG
    /// default and is written as absent).
    pub miter_limit: Option<f32>,
    /// Width profile (#389): `Some(None)` makes the stroke uniform again.
    pub width_profile: Option<Option<StrokeWidthProfile>>,
}

/// The miter limit SVG and Skia use when none is set.
pub const DEFAULT_MITER_LIMIT: f32 = 4.0;
/// Largest miter limit the editor writes.
pub const MAX_MITER_LIMIT: f32 = 100.0;

impl StrokeStyleWrite {
    pub fn is_empty(&self) -> bool {
        self.cap.is_none()
            && self.join.is_none()
            && self.dash_pattern.is_none()
            && self.dash_offset.is_none()
            && self.stroke_start.is_none()
            && self.stroke_end.is_none()
            && self.miter_limit.is_none()
            && self.width_profile.is_none()
    }

    /// Reject what no renderer can draw: a negative or non-finite dash
    /// length, a pattern whose lengths sum to zero, a non-finite offset.
    pub fn is_valid(&self) -> bool {
        let pattern_ok = self.dash_pattern.as_ref().is_none_or(|pattern| {
            pattern.is_empty()
                || (pattern.iter().all(|v| v.is_finite() && *v >= 0.0)
                    && pattern.iter().sum::<f32>() > 0.0)
        });
        let miter_ok = self
            .miter_limit
            .is_none_or(|limit| limit.is_finite() && (1.0..=MAX_MITER_LIMIT).contains(&limit));
        pattern_ok && miter_ok && self.dash_offset.is_none_or(f32::is_finite)
    }
}

/// Apply a partial style write to an existing stroke. Returns `false`
/// when the node has no stroke, the write is invalid, or nothing changed.
pub fn set_stroke_style(node: &mut PenNode, write: &StrokeStyleWrite) -> bool {
    if !write.is_valid() {
        return false;
    }
    let Some(Some(stroke)) = node_stroke_mut(node) else {
        return false;
    };
    let before = (
        stroke.cap.clone(),
        stroke.join.clone(),
        stroke.dash_pattern.clone(),
        stroke.dash_offset,
        (stroke.stroke_start, stroke.stroke_end, stroke.miter_limit),
        stroke.width_profile.clone(),
    );
    if let Some(cap) = &write.cap {
        stroke.cap = Some(cap.clone());
    }
    if let Some(join) = &write.join {
        stroke.join = Some(join.clone());
    }
    if let Some(pattern) = &write.dash_pattern {
        stroke.dash_pattern = (!pattern.is_empty()).then(|| pattern.clone());
    }
    if let Some(offset) = write.dash_offset {
        stroke.dash_offset = (offset != 0.0).then_some(offset);
    }
    if stroke.dash_pattern.is_none() {
        // A solid stroke has no phase to keep.
        stroke.dash_offset = None;
    }
    if let Some(start) = write.stroke_start {
        stroke.stroke_start = start;
    }
    if let Some(end) = write.stroke_end {
        stroke.stroke_end = end;
    }
    if let Some(limit) = write.miter_limit {
        stroke.miter_limit = ((limit - DEFAULT_MITER_LIMIT).abs() > f32::EPSILON).then_some(limit);
    }
    if let Some(profile) = &write.width_profile {
        stroke.width_profile = profile
            .clone()
            .and_then(canonical_width_profile)
            .map(Box::new);
    }
    before
        != (
            stroke.cap.clone(),
            stroke.join.clone(),
            stroke.dash_pattern.clone(),
            stroke.dash_offset,
            (stroke.stroke_start, stroke.stroke_end, stroke.miter_limit),
            stroke.width_profile.clone(),
        )
}

/// Apply a dash preset at the stroke's current width. Dotted also sets
/// round caps, without which a zero-length dash paints nothing.
pub fn set_stroke_dash_preset(node: &mut PenNode, preset: StrokeDashPreset) -> bool {
    let Some(width) = node_stroke_width(node) else {
        return false;
    };
    let write = StrokeStyleWrite {
        cap: (preset == StrokeDashPreset::Dotted).then_some(StrokeCap::Round),
        dash_pattern: Some(preset.pattern(width as f32).unwrap_or_default()),
        // A preset starts at phase 0, whatever offset an import carried.
        dash_offset: Some(0.0),
        ..StrokeStyleWrite::default()
    };
    set_stroke_style(node, &write)
}

/// One click in the Stroke section's cap / join / dash rows.
#[derive(Debug, Clone, PartialEq)]
pub enum StrokeStyleEdit {
    Cap(StrokeCap),
    Join(StrokeJoin),
    Dash(StrokeDashPreset),
    /// What the start of an open stroke draws (#389).
    Start(StrokeEndCap),
    /// What the end of an open stroke draws (#389).
    End(StrokeEndCap),
    /// Swap the start and end (the panel's swap button).
    SwapEnds,
    /// Miter limit (`1..=100`).
    MiterLimit(f32),
    /// Width profile of a line or path stroke (#389); `None` is uniform.
    WidthProfile(Option<StrokeWidthProfile>),
}

/// Apply one Stroke-section click. Dots are zero-length dashes that only
/// round caps draw, so Dotted writes a Round cap, and a None / Square cap
/// picked while Dotted is active switches the dash back to Solid (#141):
/// every click does what it says and the stroke never goes invisible.
pub fn apply_stroke_style_edit(node: &mut PenNode, edit: &StrokeStyleEdit) -> bool {
    match edit {
        StrokeStyleEdit::Cap(cap) => {
            let drops_dots = *cap != StrokeCap::Round && dotted(node);
            set_stroke_style(
                node,
                &StrokeStyleWrite {
                    cap: Some(cap.clone()),
                    dash_pattern: drops_dots.then(Vec::new),
                    ..StrokeStyleWrite::default()
                },
            )
        }
        StrokeStyleEdit::Join(join) => set_stroke_style(
            node,
            &StrokeStyleWrite {
                join: Some(join.clone()),
                ..StrokeStyleWrite::default()
            },
        ),
        StrokeStyleEdit::Dash(preset) => set_stroke_dash_preset(node, *preset),
        StrokeStyleEdit::Start(cap) => set_stroke_style(
            node,
            &StrokeStyleWrite {
                stroke_start: Some(Some(*cap)),
                ..StrokeStyleWrite::default()
            },
        ),
        StrokeStyleEdit::End(cap) => set_stroke_style(
            node,
            &StrokeStyleWrite {
                stroke_end: Some(Some(*cap)),
                ..StrokeStyleWrite::default()
            },
        ),
        StrokeStyleEdit::SwapEnds => swap_stroke_ends(node),
        StrokeStyleEdit::WidthProfile(profile) => set_stroke_style(
            node,
            &StrokeStyleWrite {
                width_profile: Some(profile.clone()),
                ..StrokeStyleWrite::default()
            },
        ),
        StrokeStyleEdit::MiterLimit(limit) => set_stroke_style(
            node,
            &StrokeStyleWrite {
                miter_limit: Some(*limit),
                ..StrokeStyleWrite::default()
            },
        ),
    }
}

/// Swap what the two ends of the node's stroke draw. An unset end reads
/// as the stroke's `cap`, so the swap is exact for every combination;
/// returns `false` when there is no stroke or both ends already match.
pub(crate) fn swap_stroke_ends(node: &mut PenNode) -> bool {
    let Some(Some(stroke)) = node_stroke_mut(node) else {
        return false;
    };
    if stroke.stroke_start == stroke.stroke_end {
        return false;
    }
    std::mem::swap(&mut stroke.stroke_start, &mut stroke.stroke_end);
    true
}

/// Whether the node's stroke draws dots: a zero-length dash, which only a
/// round cap makes visible. Not tied to the stroke width, so Dotted still
/// counts after the width changed under it.
fn dotted(node: &PenNode) -> bool {
    node_stroke(node)
        .and_then(|stroke| stroke.dash_pattern.as_deref())
        .is_some_and(|pattern| pattern.iter().step_by(2).any(|dash| *dash <= 0.0))
}

#[cfg(test)]
#[path = "stroke_style_tests.rs"]
mod tests;
