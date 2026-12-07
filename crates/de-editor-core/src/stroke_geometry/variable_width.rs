//! Variable-width strokes (#389): a width profile turned into the filled
//! outline around the centre line. The centre line is flattened, and each
//! of its segments becomes one quad offset by the local half width on both
//! sides; a wedge fills the outer gap at every smooth bend and a disc is
//! the round join at every sharp turn and the round cap at an end.
//!
//! Every piece is a separate closed polygon wound clockwise on screen
//! (turned around when it is not), and the result is filled nonzero: the
//! union can never cancel itself, so a bend tighter than the half width
//! (where one continuous offset curve would fold into a swallowtail and
//! punch a hole) still paints solid.
//!
//! Arrowheads and arms come from [`super::stroke_end_geometry`]: the
//! profile runs along the centre line it leaves, trimmed under the heads.
//! The profile applies per subpath, from its first point (`t = 0`) to its
//! last; the stops are the schema's own ([`StrokeWidthProfile::stops`]).

use super::{num, stroke_end_geometry, CentreLine, HeadCover, StrokeEnds, StrokeGeometry};
use crate::vector_edit::{parse_path_data, segment_controls, segment_count, Pt, Subpath};
use jian_ops_schema::style::{width_at, StrokeEndCap, StrokeWidthPoint};
use std::fmt::Write;

/// A vertex turning more than this gets a round join instead of a wedge.
const SHARP_TURN_COS: f64 = 0.819_152; // cos 35 degrees
/// Extra evenly spaced vertices per subpath so a profile's slope shows
/// along a straight run.
const EVEN_SPLITS: usize = 48;
/// Flattening: the largest distance, in doc px, between a curve and its
/// polyline (the scene is built once, so the outline stays smooth when
/// the canvas zooms in).
const FLATTEN_TOLERANCE: f64 = 0.01;
/// Fewest and most vertices one cubic is flattened into.
const FLATTEN_MIN_STEPS: usize = 4;
const FLATTEN_MAX_STEPS: usize = 256;
/// Inserted vertices closer than this to an existing one are skipped: a
/// sliver edge has a noisy direction and wobbles the outline.
const MIN_GAP: f64 = 0.4;
/// How far, in doc px, the quads of two neighbouring segments overlap.
const SEAM_OVERLAP: f64 = 0.25;
/// Most hit discs one run adds.
const MAX_HIT_DISCS: usize = 600;

/// Longest path string one fill of an outline may be. The native backend
/// rasterises a longer path once into a bitmap at the zoom it was first
/// drawn at (and stretches it when the canvas scales, as a 4x export
/// does), which roughens a curved outline; a shorter one is always drawn
/// as vectors. `de-host-native` keeps a test that this stays under its
/// raster threshold.
pub const VECTOR_PATH_MAX_CHARS: usize = 3500;

/// `d` cut into pieces of at most `max` characters between its closed
/// pieces (`… Z M …`). Filled one after the other with the same paint
/// they cover what the whole path does, since the outline's pieces
/// overlap and a nonzero fill never cancels. A single piece longer than
/// `max` stays whole.
pub fn split_outline(d: &str, max: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut last_cut = None;
    for (i, _) in d.match_indices(" M ") {
        if i - start > max {
            if let Some(cut) = last_cut.take() {
                out.push(&d[start..cut]);
                start = cut + 1;
            }
        }
        last_cut = Some(i);
    }
    if !d[start..].is_empty() {
        let rest = &d[start..];
        out.push(rest);
    }
    out
}

/// The outline of `subs` stroked `width` wide with the profile `stops`
/// (sorted by `t`, never empty), the arrowheads in `ends` included, or
/// `None` when there is nothing to draw (degenerate width, no stops, no
/// segment). `stroke_d` stays empty: the outline is a fill (`fill_d`).
pub fn variable_width_geometry(
    subs: &[Subpath],
    width: f64,
    stops: &[StrokeWidthPoint],
    ends: StrokeEnds,
) -> Option<StrokeGeometry> {
    if !(width.is_finite() && width > 0.0) || stops.is_empty() {
        return None;
    }
    let mut out = StrokeGeometry::default();
    let arrows = StrokeEnds {
        start: head_only(ends.start),
        end: head_only(ends.end),
        cap: StrokeEndCap::None,
    };
    let mut runs: Vec<Subpath> = subs.to_vec();
    // The arrowheads are written after the band, so the band's polygons
    // come first in `fill_d` (exporters that average the band read them).
    let mut heads_fill = String::new();
    if arrows.start != StrokeEndCap::None || arrows.end != StrokeEndCap::None {
        if let Some(heads) = stroke_end_geometry(subs, width, arrows, CentreLine::Solid) {
            heads_fill = heads.fill_d;
            out.arms_d = heads.arms_d;
            out.heads = heads.heads;
            runs = parse_path_data(&heads.stroke_d).unwrap_or_else(|| subs.to_vec());
        }
    }
    let first = runs.iter().position(|s| !s.closed && has_segments(s));
    let last = runs.iter().rposition(|s| !s.closed && has_segments(s));
    let mut drawn = false;
    for (i, sub) in runs.iter().enumerate() {
        let caps = Caps {
            start: if Some(i) == first {
                ends.start
            } else {
                ends.cap
            },
            end: if Some(i) == last { ends.end } else { ends.cap },
        };
        drawn |= outline_run(&mut out, sub, width, stops, caps);
    }
    if !heads_fill.is_empty() {
        if !out.fill_d.is_empty() {
            out.fill_d.push(' ');
        }
        out.fill_d.push_str(&heads_fill);
    }
    drawn.then_some(out)
}

/// What an end draws itself, as opposed to a head: caps are the
/// outline's own business, so only heads reach `stroke_end_geometry`.
fn head_only(end: StrokeEndCap) -> StrokeEndCap {
    match end {
        StrokeEndCap::None | StrokeEndCap::Round | StrokeEndCap::Square => StrokeEndCap::None,
        head => head,
    }
}

fn has_segments(sub: &Subpath) -> bool {
    segment_count(sub) > 0
}

/// The caps at the two ends of one open run (a head end draws itself).
#[derive(Clone, Copy)]
struct Caps {
    start: StrokeEndCap,
    end: StrokeEndCap,
}

/// One flattened vertex: position and half width.
#[derive(Clone, Copy)]
struct Vertex {
    p: Pt,
    half: f64,
}

fn outline_run(
    out: &mut StrokeGeometry,
    sub: &Subpath,
    width: f64,
    stops: &[StrokeWidthPoint],
    caps: Caps,
) -> bool {
    let Some(points) = flatten(sub) else {
        return false;
    };
    let closed = sub.closed && points.len() >= 3;
    let arc = arc_lengths(&points, closed);
    let total = *arc.last().unwrap_or(&0.0);
    if total <= f64::EPSILON {
        return false;
    }
    let (points, arc) = densify(&points, &arc, total, closed, stops);
    let verts: Vec<Vertex> = points
        .iter()
        .zip(&arc)
        .map(|(p, s)| Vertex {
            p: *p,
            half: (width * f64::from(width_at(stops, (s / total) as f32)).max(0.0)) / 2.0,
        })
        .collect();
    outline_pieces(out, &verts, closed);
    if !closed {
        let n = verts.len();
        cap_at(out, verts[0], verts[1].p, caps.start);
        cap_at(out, verts[n - 1], verts[n - 2].p, caps.end);
    }
    push_hit_discs(out, &verts, closed, width / 2.0);
    true
}

/// The run's centre line as vertices, consecutive duplicates dropped; the
/// closing duplicate of a closed run is dropped too.
fn flatten(sub: &Subpath) -> Option<Vec<Pt>> {
    let mut points: Vec<Pt> = Vec::new();
    let mut push = |p: Pt| {
        if points
            .last()
            .is_none_or(|q| (q.0 - p.0).hypot(q.1 - p.1) > 1e-6)
        {
            points.push(p);
        }
    };
    for seg in 0..segment_count(sub) {
        let c = segment_controls(sub, seg)?;
        if seg == 0 {
            push(c[0]);
        }
        let straight = c[1] == c[0] && c[2] == c[3];
        let steps = if straight { 1 } else { flatten_steps(&c) };
        for k in 1..=steps {
            push(if k == steps {
                c[3]
            } else {
                cubic(&c, k as f64 / steps as f64)
            });
        }
    }
    if sub.closed && points.len() > 1 {
        let (a, b) = (points[0], points[points.len() - 1]);
        if dist(a, b) <= 1e-6 {
            points.pop();
        }
    }
    (points.len() >= 2).then_some(points)
}

/// How many pieces a cubic needs for its polyline to stay within
/// [`FLATTEN_TOLERANCE`]: the error of `n` equal parameter steps is at
/// most `0.75 · max(|P0 − 2·P1 + P2|, |P1 − 2·P2 + P3|) / n²`.
fn flatten_steps(c: &[Pt; 4]) -> usize {
    let second = |a: Pt, b: Pt, d: Pt| (a.0 - 2.0 * b.0 + d.0).hypot(a.1 - 2.0 * b.1 + d.1);
    let bend = second(c[0], c[1], c[2]).max(second(c[1], c[2], c[3]));
    let steps = (0.75 * bend / FLATTEN_TOLERANCE).sqrt().ceil();
    if steps.is_finite() {
        (steps as usize).clamp(FLATTEN_MIN_STEPS, FLATTEN_MAX_STEPS)
    } else {
        FLATTEN_MAX_STEPS
    }
}

fn cubic(c: &[Pt; 4], t: f64) -> Pt {
    let u = 1.0 - t;
    let (a, b, d, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    (
        a * c[0].0 + b * c[1].0 + d * c[2].0 + e * c[3].0,
        a * c[0].1 + b * c[1].1 + d * c[2].1 + e * c[3].1,
    )
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Cumulative length at each vertex (a closed run's last entry is its
/// full perimeter, one past the vertices).
fn arc_lengths(points: &[Pt], closed: bool) -> Vec<f64> {
    let mut arc = vec![0.0];
    let mut sum = 0.0;
    for pair in points.windows(2) {
        sum += dist(pair[0], pair[1]);
        arc.push(sum);
    }
    if closed {
        sum += dist(points[points.len() - 1], points[0]);
        arc.push(sum);
    }
    arc
}

/// Insert vertices at every stop and at even steps, so the width follows
/// the profile along a straight run too. Returns the vertices (a closed
/// run keeps no closing duplicate) and each one's arc length.
fn densify(
    points: &[Pt],
    arc: &[f64],
    total: f64,
    closed: bool,
    stops: &[StrokeWidthPoint],
) -> (Vec<Pt>, Vec<f64>) {
    let mut marks: Vec<f64> = stops
        .iter()
        .map(|s| f64::from(s.t) * total)
        .chain((1..EVEN_SPLITS).map(|k| total * k as f64 / EVEN_SPLITS as f64))
        .filter(|s| *s > 1e-9 && *s < total - 1e-9)
        .collect();
    marks.sort_by(f64::total_cmp);
    let seg_count = if closed {
        points.len()
    } else {
        points.len() - 1
    };
    let mut out_points = Vec::new();
    let mut out_arc = Vec::new();
    let mut next = 0;
    for i in 0..seg_count {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        let (s0, s1) = (arc[i], arc[i + 1]);
        out_points.push(a);
        out_arc.push(s0);
        while next < marks.len() && marks[next] < s1 - 1e-9 {
            let s = marks[next];
            next += 1;
            if s <= s0 + MIN_GAP || s >= s1 - MIN_GAP {
                continue;
            }
            let f = (s - s0) / (s1 - s0);
            out_points.push((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f));
            out_arc.push(s);
        }
    }
    if !closed {
        out_points.push(points[points.len() - 1]);
        out_arc.push(total);
    }
    (out_points, out_arc)
}

/// Unit direction of the edge `a -> b`; `None` for a zero-length edge.
fn direction(a: Pt, b: Pt) -> Option<Pt> {
    let len = dist(a, b);
    (len > 1e-9).then(|| ((b.0 - a.0) / len, (b.1 - a.1) / len))
}

/// The unit normal on the screen-up side of a direction (`+x` -> `-y`).
fn normal(d: Pt) -> Pt {
    (d.1, -d.0)
}

fn offset(v: Vertex, n: Pt, side: f64) -> Pt {
    (v.p.0 + side * n.0 * v.half, v.p.1 + side * n.1 * v.half)
}

/// The quad of every segment, a wedge on the outer side of every smooth
/// bend and a disc at every sharp one.
fn outline_pieces(out: &mut StrokeGeometry, verts: &[Vertex], closed: bool) {
    let n = verts.len();
    let edges = if closed { n } else { n - 1 };
    let dirs: Vec<Option<Pt>> = (0..edges)
        .map(|i| direction(verts[i].p, verts[(i + 1) % n].p))
        .collect();
    for (i, dir) in dirs.iter().enumerate() {
        let Some(d) = dir else {
            continue;
        };
        let (a, b, nm) = (verts[i], verts[(i + 1) % n], normal(*d));
        // Quads that meet at a vertex overlap a little: the shared edge of
        // two exactly adjacent polygons shows as a faint seam when the
        // rasteriser anti-aliases each edge alone. A run's own ends stay put.
        let reach = |at_end: bool, joined: bool| if joined && at_end { SEAM_OVERLAP } else { 0.0 };
        let (back, ahead) = (
            reach(true, closed || i > 0),
            reach(true, closed || i + 1 < edges),
        );
        let a = Vertex {
            p: (a.p.0 - d.0 * back, a.p.1 - d.1 * back),
            ..a
        };
        let b = Vertex {
            p: (b.p.0 + d.0 * ahead, b.p.1 + d.1 * ahead),
            ..b
        };
        ring_cw(
            &mut out.fill_d,
            &[
                offset(a, nm, 1.0),
                offset(b, nm, 1.0),
                offset(b, nm, -1.0),
                offset(a, nm, -1.0),
            ],
        );
    }
    let joins = if closed { 0..n } else { 1..n - 1 };
    for k in joins {
        let (before, after) = (dirs[(k + edges - 1) % edges], dirs[k % edges]);
        let (Some(d0), Some(d1)) = (before, after) else {
            continue;
        };
        let v = verts[k];
        if d0.0 * d1.0 + d0.1 * d1.1 < SHARP_TURN_COS {
            disc(&mut out.fill_d, v.p, v.half);
            continue;
        }
        let cross = d0.0 * d1.1 - d0.1 * d1.0;
        if cross.abs() * v.half < 1e-4 {
            continue;
        }
        let side = if cross > 0.0 { 1.0 } else { -1.0 };
        ring_cw(
            &mut out.fill_d,
            &[
                v.p,
                offset(v, normal(d0), side),
                offset(v, normal(d1), side),
            ],
        );
    }
}

/// `M p0 L p1 … Z`, turned around when it winds counter-clockwise on
/// screen, so every piece of one outline winds the same way.
fn ring_cw(d: &mut String, points: &[Pt]) {
    let n = points.len();
    let area: f64 = (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum();
    if area.abs() < 1e-9 {
        return;
    }
    let order: Vec<Pt> = if area > 0.0 {
        points.to_vec()
    } else {
        points.iter().rev().copied().collect()
    };
    for (i, p) in order.iter().enumerate() {
        super::push_cmd(d, if i == 0 { 'M' } else { 'L' }, &[*p]);
    }
    d.push_str(" Z");
}

/// A circle of `r` around `c`, clockwise on screen.
fn disc(d: &mut String, c: Pt, r: f64) {
    if r <= 0.01 {
        return;
    }
    if !d.is_empty() {
        d.push(' ');
    }
    let _ = write!(
        d,
        "M {} {} A {r} {r} 0 0 1 {} {} A {r} {r} 0 0 1 {} {} Z",
        num(c.0 + r),
        num(c.1),
        num(c.0 - r),
        num(c.1),
        num(c.0 + r),
        num(c.1),
        r = num(r)
    );
}

/// The cap of an open run at `at`, whose neighbour inside the run is
/// `inner`.
fn cap_at(out: &mut StrokeGeometry, at: Vertex, inner: Pt, cap: StrokeEndCap) {
    match cap {
        StrokeEndCap::Round => disc(&mut out.fill_d, at.p, at.half),
        StrokeEndCap::Square => {
            let Some(d) = direction(inner, at.p) else {
                return;
            };
            let nm = normal(d);
            let back = Vertex {
                p: (at.p.0 + d.0 * at.half, at.p.1 + d.1 * at.half),
                half: at.half,
            };
            ring_cw(
                &mut out.fill_d,
                &[
                    offset(at, nm, 1.0),
                    offset(back, nm, 1.0),
                    offset(back, nm, -1.0),
                    offset(at, nm, -1.0),
                ],
            );
        }
        // Heads draw themselves; `none` is a butt end.
        _ => {}
    }
}

/// Discs covering the parts wider than the base stroke, for hit-testing
/// (the plain band is the line / path hit-test's own business). They sit
/// along every segment, a half radius apart, with the width there as
/// radius, so a wide part is hit between vertices as well as at them.
fn push_hit_discs(out: &mut StrokeGeometry, verts: &[Vertex], closed: bool, base_half: f64) {
    let n = verts.len();
    let edges = if closed { n } else { n - 1 };
    let wide = base_half + 0.5;
    let mut added = 0;
    for i in 0..edges {
        let (a, b) = (verts[i], verts[(i + 1) % n]);
        if a.half <= wide && b.half <= wide {
            continue;
        }
        let length = dist(a.p, b.p);
        let mut at = 0.0;
        while at <= length {
            let f = if length > 0.0 { at / length } else { 0.0 };
            let radius = a.half + (b.half - a.half) * f;
            if radius > wide {
                out.heads.push(HeadCover {
                    center: (a.p.0 + (b.p.0 - a.p.0) * f, a.p.1 + (b.p.1 - a.p.1) * f),
                    radius,
                });
                added += 1;
                if added >= MAX_HIT_DISCS {
                    return;
                }
            }
            at += (radius * 0.5).max(0.5);
        }
    }
}

#[cfg(test)]
#[path = "variable_width_tests.rs"]
mod tests;
