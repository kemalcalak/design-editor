use super::*;
use crate::vector_edit::Subpath;
use jian_ops_schema::style::StrokeWidthPoint;

fn stop(t: f32, width: f32) -> StrokeWidthPoint {
    StrokeWidthPoint { t, width }
}

fn ends(start: StrokeEndCap, end: StrokeEndCap) -> StrokeEnds {
    StrokeEnds {
        start,
        end,
        cap: StrokeEndCap::None,
    }
}

fn line() -> Vec<Subpath> {
    vec![Subpath::polyline(&[(0.0, 0.0), (100.0, 0.0)])]
}

/// Vertices of an outline written by this module: every `M` / `L` point
/// and the end points of the arcs (a disc's left and right extremes).
fn outline_points(d: &str) -> Vec<(f64, f64)> {
    let mut points = Vec::new();
    let tokens: Vec<&str> = d.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        match tokens[i] {
            "M" | "L" => {
                points.push((
                    tokens[i + 1].parse().unwrap(),
                    tokens[i + 2].parse().unwrap(),
                ));
                i += 3;
            }
            "A" => {
                points.push((
                    tokens[i + 6].parse().unwrap(),
                    tokens[i + 7].parse().unwrap(),
                ));
                i += 8;
            }
            _ => i += 1,
        }
    }
    points
}

fn bounds(d: &str) -> (f64, f64, f64, f64) {
    let pts = outline_points(d);
    let fold = |f: fn(f64, f64) -> f64, pick: fn(&(f64, f64)) -> f64, init: f64| {
        pts.iter().map(pick).fold(init, f)
    };
    (
        fold(f64::min, |p| p.0, f64::MAX),
        fold(f64::min, |p| p.1, f64::MAX),
        fold(f64::max, |p| p.0, f64::MIN),
        fold(f64::max, |p| p.1, f64::MIN),
    )
}

fn half_height_near(d: &str, x: f64, tolerance: f64) -> f64 {
    outline_points(d)
        .iter()
        .filter(|p| (p.0 - x).abs() <= tolerance)
        .map(|p| p.1.abs())
        .fold(0.0, f64::max)
}

#[test]
fn a_uniform_profile_covers_the_plain_stroke_band() {
    let geometry = variable_width_geometry(
        &line(),
        10.0,
        &[stop(0.0, 1.0), stop(1.0, 1.0)],
        ends(StrokeEndCap::None, StrokeEndCap::None),
    )
    .expect("outline");
    assert!(geometry.stroke_d.is_empty(), "the outline is a fill");
    let (x0, y0, x1, y1) = bounds(&geometry.fill_d);
    assert_eq!((x0, x1), (0.0, 100.0));
    assert_eq!((y0, y1), (-5.0, 5.0));
}

#[test]
fn taper_end_narrows_to_a_point_and_keeps_the_start_width() {
    let geometry = variable_width_geometry(
        &line(),
        10.0,
        &[stop(0.0, 1.0), stop(1.0, 0.0)],
        ends(StrokeEndCap::None, StrokeEndCap::None),
    )
    .expect("outline");
    assert!(half_height_near(&geometry.fill_d, 0.0, 0.01) > 4.99);
    assert!(half_height_near(&geometry.fill_d, 100.0, 0.01) < 0.01);
    let mid = half_height_near(&geometry.fill_d, 50.0, 0.3);
    assert!((mid - 2.5).abs() < 0.1, "half width at the middle: {mid}");
}

#[test]
fn taper_both_is_widest_in_the_middle() {
    let geometry = variable_width_geometry(
        &line(),
        12.0,
        &[stop(0.0, 0.0), stop(0.5, 1.0), stop(1.0, 0.0)],
        ends(StrokeEndCap::None, StrokeEndCap::None),
    )
    .expect("outline");
    assert!(half_height_near(&geometry.fill_d, 0.0, 0.01) < 0.01);
    assert!(half_height_near(&geometry.fill_d, 100.0, 0.01) < 0.01);
    assert!((half_height_near(&geometry.fill_d, 50.0, 0.3) - 6.0).abs() < 0.1);
}

#[test]
fn caps_follow_the_local_width() {
    let round = variable_width_geometry(
        &line(),
        10.0,
        &[stop(0.0, 1.0), stop(1.0, 0.0)],
        ends(StrokeEndCap::Round, StrokeEndCap::Round),
    )
    .expect("outline");
    let (x0, _, x1, _) = bounds(&round.fill_d);
    assert_eq!(x0, -5.0, "a full-width round cap at the start");
    assert_eq!(x1, 100.0, "a zero-width tip has no cap to draw");
    let square = variable_width_geometry(
        &line(),
        10.0,
        &[stop(0.0, 1.0), stop(1.0, 1.0)],
        ends(StrokeEndCap::Square, StrokeEndCap::Square),
    )
    .expect("outline");
    let (x0, _, x1, _) = bounds(&square.fill_d);
    assert_eq!((x0, x1), (-5.0, 105.0));
}

#[test]
fn arrowheads_trim_the_centre_line_and_keep_their_shape() {
    let geometry = variable_width_geometry(
        &line(),
        4.0,
        &[stop(0.0, 1.0), stop(1.0, 0.5)],
        ends(StrokeEndCap::None, StrokeEndCap::TriangleArrow),
    )
    .expect("outline");
    let (_, _, x1, _) = bounds(&geometry.fill_d);
    assert!(x1 > 99.9 && x1 <= 100.0, "the tip sits on the end: {x1}");
    // The outline alone stops where the head begins.
    let head = crate::stroke_geometry::head_length(4.0);
    let body_end = 100.0 - head;
    let beyond: Vec<_> = outline_points(&geometry.fill_d)
        .into_iter()
        .filter(|p| p.0 > body_end + 0.01 && p.1.abs() < 0.01)
        .collect();
    assert!(
        beyond.iter().all(|p| p.0 > 99.9),
        "only the head's tip lies past the trimmed line: {beyond:?}"
    );
    assert!(!geometry.heads.is_empty(), "the head is hit-testable");
}

#[test]
fn a_sharp_turn_gets_a_round_join() {
    let corner = vec![Subpath::polyline(&[(0.0, 0.0), (50.0, 0.0), (50.0, 50.0)])];
    let geometry = variable_width_geometry(
        &corner,
        10.0,
        &[stop(0.0, 1.0), stop(1.0, 1.0)],
        ends(StrokeEndCap::None, StrokeEndCap::None),
    )
    .expect("outline");
    assert!(
        geometry.fill_d.contains(" A 5 5 0 0 1 "),
        "{}",
        geometry.fill_d
    );
    let (_, _, x1, _) = bounds(&geometry.fill_d);
    assert!(x1 >= 55.0, "the join covers the outside of the corner");
}

#[test]
fn a_smooth_closed_path_is_a_band_and_a_sharp_one_gets_round_joins() {
    let n = 24;
    let circle: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * f64::from(i) / f64::from(n);
            (50.0 + 40.0 * a.cos(), 50.0 + 40.0 * a.sin())
        })
        .collect();
    let mut ring_sub = Subpath::polyline(&circle);
    ring_sub.closed = true;
    let uniform = [stop(0.0, 1.0), stop(1.0, 1.0)];
    let geometry = variable_width_geometry(
        &[ring_sub],
        6.0,
        &uniform,
        ends(StrokeEndCap::Round, StrokeEndCap::Round),
    )
    .expect("outline");
    assert!(
        !geometry.fill_d.contains(" A "),
        "a smooth ring needs no disc"
    );
    assert_ne!(
        winding(&geometry.fill_d, 90.0, 50.0),
        0,
        "the band is solid"
    );
    assert_eq!(
        winding(&geometry.fill_d, 50.0, 50.0),
        0,
        "the middle is open"
    );
    let (x0, _, x1, _) = bounds(&geometry.fill_d);
    assert!((x0 - 7.0).abs() < 0.5, "outer edge near r + 3: {x0}");
    assert!((x1 - 93.0).abs() < 0.5, "{x1}");

    let mut square = Subpath::polyline(&[(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)]);
    square.closed = true;
    let geometry = variable_width_geometry(
        &[square],
        4.0,
        &uniform,
        ends(StrokeEndCap::None, StrokeEndCap::None),
    )
    .expect("outline");
    assert_eq!(
        geometry.fill_d.matches(" A ").count(),
        8,
        "a disc (two arcs) at each of the four corners"
    );
}

#[test]
fn degenerate_input_draws_nothing() {
    let none = ends(StrokeEndCap::None, StrokeEndCap::None);
    let uniform = [stop(0.0, 1.0)];
    assert!(variable_width_geometry(&line(), 0.0, &uniform, none).is_none());
    assert!(variable_width_geometry(&line(), 4.0, &[], none).is_none());
    let point = vec![Subpath::polyline(&[(3.0, 3.0), (3.0, 3.0)])];
    assert!(variable_width_geometry(&point, 4.0, &uniform, none).is_none());
}

fn hit(g: &StrokeGeometry, x: f64, y: f64) -> bool {
    g.heads
        .iter()
        .any(|h| (h.center.0 - x).hypot(h.center.1 - y) <= h.radius)
}

#[test]
fn a_bulge_on_a_long_line_is_hit_between_its_vertices() {
    let long = vec![Subpath::polyline(&[(0.0, 0.0), (600.0, 0.0)])];
    let g = variable_width_geometry(
        &long,
        10.0,
        &[stop(0.0, 1.0), stop(0.5, 3.0), stop(1.0, 1.0)],
        ends(StrokeEndCap::None, StrokeEndCap::None),
    )
    .expect("outline");
    // The painted half width near the middle is about 15 px.
    let mut x = 150.0;
    while x < 450.0 {
        let t: f64 = x / 600.0;
        let half = 5.0 * (1.0 + 2.0 * (1.0 - (t - 0.5).abs() * 2.0));
        if half > 6.0 {
            assert!(hit(&g, x, half * 0.9), "x = {x}, half = {half}");
            assert!(hit(&g, x, -half * 0.9), "x = {x}, half = {half}");
        }
        x += 3.7;
    }
    assert!(!hit(&g, 300.0, 40.0), "nothing past the painted band");
    assert!(g.heads.len() <= MAX_HIT_DISCS);
}

/// The winding number of `(x, y)` over every ring of `d` (`M … L … Z`).
fn winding(d: &str, x: f64, y: f64) -> i32 {
    let mut total = 0;
    let mut ring: Vec<(f64, f64)> = Vec::new();
    let tokens: Vec<&str> = d.split_whitespace().collect();
    let mut i = 0;
    let mut close = |ring: &mut Vec<(f64, f64)>| {
        let n = ring.len();
        for k in 0..n {
            let (a, b) = (ring[k], ring[(k + 1) % n]);
            if (a.1 <= y) != (b.1 <= y) {
                let cross = (b.0 - a.0) * (y - a.1) - (x - a.0) * (b.1 - a.1);
                if b.1 > a.1 && cross > 0.0 {
                    total += 1;
                } else if b.1 <= a.1 && cross < 0.0 {
                    total -= 1;
                }
            }
        }
        ring.clear();
    };
    while i < tokens.len() {
        match tokens[i] {
            "M" | "L" => {
                ring.push((
                    tokens[i + 1].parse().unwrap(),
                    tokens[i + 2].parse().unwrap(),
                ));
                i += 3;
            }
            "Z" => {
                close(&mut ring);
                i += 1;
            }
            _ => i += 1,
        }
    }
    total
}

#[test]
fn a_bend_tighter_than_the_half_width_stays_solid() {
    // A hairpin of radius about 10 stroked 3.25 times 12 px wide: the half
    // width (19.5) is twice the radius, where one continuous offset curve
    // folds into a swallowtail.
    let hairpin = crate::vector_edit::parse_path_data("M0 0 C40 0 40 20 0 20").unwrap();
    let g = variable_width_geometry(
        &hairpin,
        12.0,
        &[stop(0.0, 3.25), stop(1.0, 3.25)],
        ends(StrokeEndCap::None, StrokeEndCap::None),
    )
    .expect("outline");
    let n = 200;
    for k in 0..=n {
        let t = f64::from(k) / f64::from(n);
        let u = 1.0 - t;
        // The centre line itself, and points 10 px to either side of it.
        let x = 3.0 * u * t * t * 40.0 + 3.0 * u * u * t * 40.0 + t * t * t * 0.0;
        let y = 3.0 * u * t * t * 20.0 + t * t * t * 20.0;
        assert_ne!(winding(&g.fill_d, x, y), 0, "a hole at t = {t}");
    }
    // The inside of the bend, which the folded offset would leave empty.
    assert_ne!(
        winding(&g.fill_d, 20.0, 10.0),
        0,
        "the bend's inside is painted"
    );
}

#[test]
fn curves_flatten_within_the_tolerance() {
    let c = [(60.0, 0.0), (93.0, 0.0), (120.0, 27.0), (120.0, 60.0)];
    let steps = flatten_steps(&c);
    assert!(steps > 20 && steps <= FLATTEN_MAX_STEPS, "{steps}");
    // The polyline's worst distance from the curve, at the mid-chord.
    let worst = (0..steps)
        .map(|k| {
            let (t0, t1) = (k as f64 / steps as f64, (k + 1) as f64 / steps as f64);
            let (a, b, m) = (cubic(&c, t0), cubic(&c, t1), cubic(&c, (t0 + t1) / 2.0));
            let chord = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            dist(m, chord)
        })
        .fold(0.0, f64::max);
    assert!(worst <= FLATTEN_TOLERANCE, "{worst}");
    // A straight cubic still costs the minimum.
    let straight = [(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (30.0, 0.0)];
    assert_eq!(flatten_steps(&straight), FLATTEN_MIN_STEPS);
}

#[test]
fn an_outline_is_cut_between_closed_pieces_and_loses_nothing() {
    // A zigzag with many bends, so the outline is several times the limit.
    let points: Vec<(f64, f64)> = (0..60)
        .map(|i| (i as f64 * 30.0, if i % 2 == 0 { 0.0 } else { 40.0 }))
        .collect();
    let g = variable_width_geometry(
        &[Subpath::polyline(&points)],
        10.0,
        &[stop(0.0, 0.5), stop(0.5, 2.0), stop(1.0, 0.5)],
        ends(StrokeEndCap::Round, StrokeEndCap::Round),
    )
    .expect("outline");
    assert!(
        g.fill_d.len() > VECTOR_PATH_MAX_CHARS * 2,
        "{}",
        g.fill_d.len()
    );
    let pieces = split_outline(&g.fill_d, VECTOR_PATH_MAX_CHARS);
    assert!(pieces.len() > 2);
    assert!(pieces.iter().all(|p| p.len() <= VECTOR_PATH_MAX_CHARS));
    assert!(pieces
        .iter()
        .all(|p| p.starts_with('M') && p.ends_with('Z')));
    assert_eq!(pieces.join(" "), g.fill_d);
    assert_eq!(split_outline("M 0 0 L 1 1 Z", 3500), vec!["M 0 0 L 1 1 Z"]);
}
