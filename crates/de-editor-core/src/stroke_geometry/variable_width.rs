//! Variable-width strokes (#389): a width profile turned into the filled
//! outline around the centre line. The centre line is flattened, offset
//! along its normals by half the local width, and written as strips
//! (one polygon per smooth stretch) plus a disc at every sharp turn (the
//! round join) and at every round cap. Every shape winds clockwise on
//! screen, so the nonzero fill never cancels where two overlap.
//!
//! Arrowheads and arms come from [`super::stroke_end_geometry`]: the
//! profile runs along the centre line it leaves, trimmed under the heads.
//! The profile applies per subpath, from its first point (`t = 0`) to its
//! last; the stops are the schema's own ([`StrokeWidthProfile::stops`]).

use super::{num, stroke_end_geometry, CentreLine, HeadCover, StrokeEnds, StrokeGeometry};
use crate::vector_edit::{parse_path_data, segment_controls, segment_count, Pt, Subpath};
use jian_ops_schema::style::{width_at, StrokeEndCap, StrokeWidthPoint};
use std::fmt::Write;

/// A vertex turning more than this gets a round join instead of a mitre.
const SHARP_TURN_COS: f64 = 0.819_152; // cos 35 degrees
/// Extra evenly spaced vertices per subpath so a profile's slope shows
/// along a straight run.
const EVEN_SPLITS: usize = 48;
/// Flattening: a curve gets one vertex per this many px of control polygon.
const FLATTEN_STEP: f64 = 3.0;
/// Inserted vertices closer than this to an existing one are skipped: a
/// sliver edge has a noisy direction and wobbles the outline.
const MIN_GAP: f64 = 0.4;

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
    if arrows.start != StrokeEndCap::None || arrows.end != StrokeEndCap::None {
        if let Some(heads) = stroke_end_geometry(subs, width, arrows, CentreLine::Solid) {
            out.fill_d = heads.fill_d;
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
    let Some(mut points) = flatten(sub) else {
        return false;
    };
    let closed = sub.closed && points.len() >= 3;
    let arc = arc_lengths(&points, closed);
    let total = *arc.last().unwrap_or(&0.0);
    if total <= f64::EPSILON {
        return false;
    }
    let (points_dense, arc_dense) = densify(&points, &arc, total, closed, stops);
    points = points_dense;
    let mut verts: Vec<Vertex> = points
        .iter()
        .zip(&arc_dense)
        .map(|(p, s)| Vertex {
            p: *p,
            half: (width * f64::from(width_at(stops, (s / total) as f32)).max(0.0)) / 2.0,
        })
        .collect();
    if closed {
        if signed_area(&points) < 0.0 {
            // Counter-clockwise on screen: turn it, so the band winds like
            // every other shape.
            verts.reverse();
        }
        outline_closed(out, &verts);
    } else {
        outline_open(out, &verts, caps);
    }
    push_hit_discs(out, &verts, width / 2.0);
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
        let steps = if straight {
            1
        } else {
            let poly = dist(c[0], c[1]) + dist(c[1], c[2]) + dist(c[2], c[3]);
            ((poly / FLATTEN_STEP).ceil() as usize).clamp(6, 96)
        };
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

fn signed_area(points: &[Pt]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f64>()
        / 2.0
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

/// Strips and joins of an open run: every smooth stretch between two
/// sharp vertices is one polygon, a sharp vertex is a disc, the two ends
/// get their caps.
fn outline_open(out: &mut StrokeGeometry, verts: &[Vertex], caps: Caps) {
    let n = verts.len();
    if n < 2 {
        return;
    }
    let sharp = sharp_flags(verts, false);
    strips(out, verts, &sharp);
    cap_at(out, verts[0], verts[1].p, caps.start);
    cap_at(out, verts[n - 1], verts[n - 2].p, caps.end);
}

/// A closed run: one annulus when nothing turns sharply, else strips
/// starting at a sharp vertex.
fn outline_closed(out: &mut StrokeGeometry, verts: &[Vertex]) {
    let sharp = sharp_flags(verts, true);
    let Some(start) = sharp.iter().position(|s| *s) else {
        let n = verts.len();
        let side = |sign: f64| -> Vec<Pt> {
            (0..n)
                .map(|k| {
                    let (off, _) = offset_at(verts, k, true);
                    let v = verts[k];
                    (v.p.0 + sign * off.0 * v.half, v.p.1 + sign * off.1 * v.half)
                })
                .collect()
        };
        let outer = side(1.0);
        let mut inner = side(-1.0);
        inner.reverse();
        ring(&mut out.fill_d, &outer);
        ring(&mut out.fill_d, &inner);
        return;
    };
    // Rotate to begin at a sharp vertex, and close the loop on a copy of
    // it, so the strips run between sharp vertices.
    let n = verts.len();
    let mut rotated: Vec<Vertex> = (0..=n).map(|k| verts[(start + k) % n]).collect();
    let mut flags: Vec<bool> = (0..=n).map(|k| sharp[(start + k) % n]).collect();
    flags[n] = true;
    rotated[n] = verts[start];
    strips(out, &rotated, &flags);
    disc(&mut out.fill_d, rotated[0].p, rotated[0].half);
}

/// Which vertices turn too sharply for a mitre. The ends of an open run
/// are never flagged (their caps are separate).
fn sharp_flags(verts: &[Vertex], closed: bool) -> Vec<bool> {
    let n = verts.len();
    (0..n)
        .map(|k| {
            if !closed && (k == 0 || k == n - 1) {
                return false;
            }
            let prev = verts[(k + n - 1) % n].p;
            let next = verts[(k + 1) % n].p;
            match (direction(prev, verts[k].p), direction(verts[k].p, next)) {
                (Some(a), Some(b)) => a.0 * b.0 + a.1 * b.1 < SHARP_TURN_COS,
                _ => false,
            }
        })
        .collect()
}

/// The offset direction at vertex `k` and the cosine of its turn: the
/// edge's own normal at an end, the mitre normal inside a smooth stretch.
fn offset_at(verts: &[Vertex], k: usize, closed: bool) -> (Pt, f64) {
    let n = verts.len();
    let before = (closed || k > 0)
        .then(|| direction(verts[(k + n - 1) % n].p, verts[k].p))
        .flatten();
    let after = (closed || k + 1 < n)
        .then(|| direction(verts[k].p, verts[(k + 1) % n].p))
        .flatten();
    match (before, after) {
        (Some(a), Some(b)) => {
            let (na, nb) = (normal(a), normal(b));
            let dot = na.0 * nb.0 + na.1 * nb.1;
            let k = 1.0 / (1.0 + dot).max(0.3);
            ((k * (na.0 + nb.0), k * (na.1 + nb.1)), dot)
        }
        (Some(d), None) | (None, Some(d)) => (normal(d), 1.0),
        (None, None) => ((0.0, -1.0), 1.0),
    }
}

/// One polygon per smooth stretch of `verts`, broken at `sharp`
/// vertices; every sharp vertex inside the run also gets a disc (the
/// round join).
fn strips(out: &mut StrokeGeometry, verts: &[Vertex], sharp: &[bool]) {
    let n = verts.len();
    let mut from = 0;
    for k in 1..n {
        if !(sharp[k] || k == n - 1) {
            continue;
        }
        strip(&mut out.fill_d, &verts[from..=k]);
        if sharp[k] && k < n - 1 {
            disc(&mut out.fill_d, verts[k].p, verts[k].half);
        }
        from = k;
    }
}

/// The polygon around one smooth stretch: its two offset sides.
fn strip(d: &mut String, run: &[Vertex]) {
    if run.len() < 2 {
        return;
    }
    let mut left = Vec::with_capacity(run.len());
    let mut right = Vec::with_capacity(run.len());
    for (k, v) in run.iter().enumerate() {
        let (off, _) = offset_at(run, k, false);
        left.push((v.p.0 + off.0 * v.half, v.p.1 + off.1 * v.half));
        right.push((v.p.0 - off.0 * v.half, v.p.1 - off.1 * v.half));
    }
    right.reverse();
    left.extend(right);
    ring(d, &left);
}

/// `M p0 L p1 … Z`.
fn ring(d: &mut String, points: &[Pt]) {
    for (i, p) in points.iter().enumerate() {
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
            let back = Vertex {
                p: (at.p.0 + d.0 * at.half, at.p.1 + d.1 * at.half),
                half: at.half,
            };
            strip(&mut out.fill_d, &[at, back]);
        }
        // Heads draw themselves; `none` is a butt end.
        _ => {}
    }
}

/// Discs covering the wide parts, for hit-testing: the plain band is the
/// line / path hit-test's own business, so only parts wider than the base
/// stroke add one (a few per run, not one per vertex).
fn push_hit_discs(out: &mut StrokeGeometry, verts: &[Vertex], base_half: f64) {
    for v in verts.iter().step_by(4) {
        if v.half > base_half + 0.5 {
            out.heads.push(HeadCover {
                center: v.p,
                radius: v.half,
            });
        }
    }
}

/// The mean width of an outline written by [`variable_width_geometry`]:
/// twice its net polygon area over its perimeter (the strips are a band
/// of width `w` and length `L`, area `w·L`, perimeter about `2·L`), for
/// exporters whose stroke has one width (PPTX). Discs (round joins and
/// caps) are left out. `None` when the outline has no polygon.
pub fn average_outline_width(fill_d: &str) -> Option<f64> {
    let mut area = 0.0;
    let mut perimeter = 0.0;
    let mut ring: Vec<Pt> = Vec::new();
    let mut has_arc = false;
    let mut flush = |ring: &mut Vec<Pt>, has_arc: &mut bool| {
        if !*has_arc && ring.len() >= 3 {
            let n = ring.len();
            for i in 0..n {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                area += (a.0 * b.1 - b.0 * a.1) / 2.0;
                perimeter += dist(a, b);
            }
        }
        ring.clear();
        *has_arc = false;
    };
    let tokens: Vec<&str> = fill_d.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        match tokens[i] {
            "M" => {
                flush(&mut ring, &mut has_arc);
                ring.push((
                    tokens.get(i + 1)?.parse().ok()?,
                    tokens.get(i + 2)?.parse().ok()?,
                ));
                i += 3;
            }
            "L" => {
                ring.push((
                    tokens.get(i + 1)?.parse().ok()?,
                    tokens.get(i + 2)?.parse().ok()?,
                ));
                i += 3;
            }
            "A" => {
                has_arc = true;
                i += 8;
            }
            _ => i += 1,
        }
    }
    flush(&mut ring, &mut has_arc);
    (perimeter > 0.0).then(|| 2.0 * area.abs() / perimeter)
}

#[cfg(test)]
#[path = "variable_width_tests.rs"]
mod tests;
