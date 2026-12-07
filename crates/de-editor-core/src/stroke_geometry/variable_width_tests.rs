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
    let mid = half_height_near(&geometry.fill_d, 50.0, 0.01);
    assert!((mid - 2.5).abs() < 0.05, "half width at the middle: {mid}");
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
    assert!((half_height_near(&geometry.fill_d, 50.0, 0.01) - 6.0).abs() < 0.01);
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
fn a_smooth_closed_path_is_an_annulus_and_a_sharp_one_is_strips() {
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
    assert_eq!(
        geometry.fill_d.matches('M').count(),
        2,
        "outer + inner ring"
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

#[test]
fn the_average_width_of_an_outline_is_near_the_mean_of_its_profile() {
    let taper = variable_width_geometry(
        &line(),
        10.0,
        &[stop(0.0, 1.0), stop(1.0, 0.0)],
        ends(StrokeEndCap::None, StrokeEndCap::None),
    )
    .expect("outline");
    let average = average_outline_width(&taper.fill_d).expect("average");
    assert!(
        (average - 5.0).abs() < 0.6,
        "taper end averages half: {average}"
    );
    let uniform = variable_width_geometry(
        &line(),
        10.0,
        &[stop(0.0, 1.0), stop(1.0, 1.0)],
        ends(StrokeEndCap::None, StrokeEndCap::None),
    )
    .expect("outline");
    let average = average_outline_width(&uniform.fill_d).expect("average");
    assert!((average - 10.0).abs() < 1.0, "{average}");
    assert_eq!(average_outline_width(""), None);
}
