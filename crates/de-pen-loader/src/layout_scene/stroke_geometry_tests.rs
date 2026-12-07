use super::*;
use jian_ops_schema::node::PenNode;
use std::collections::BTreeMap;

/// The payload the adapter builds for `json` laid out at `rect`.
fn payload(json: &str, rect: [f32; 4]) -> NodePayload {
    let node: PenNode = serde_json::from_str(json).expect("node");
    let rects = BTreeMap::from([("l".to_owned(), rect), ("p".to_owned(), rect)]);
    crate::adapter::node_to_payload(&node, &rects)
}

const STROKE: &str = r##""stroke":{"thickness":2,"cap":"round","strokeEnd":"triangle_arrow","fill":[{"type":"solid","color":"#000000"}]}"##;

#[test]
fn a_line_without_end_caps_has_no_geometry() {
    let n = payload(
        r#"{"type":"line","id":"l","x":50,"y":20,"x2":100,"y2":0,"stroke":{"thickness":2}}"#,
        [50.0, 20.0, 100.0, 0.0],
    );
    assert!(scene_stroke_geometry(&n).is_none());
}

#[test]
fn a_line_arrow_is_local_to_the_box_and_falls_back_to_cap_at_the_start() {
    let n = payload(
        &format!(r#"{{"type":"line","id":"l","x":50,"y":20,"x2":100,"y2":0,{STROKE}}}"#),
        [50.0, 20.0, 100.0, 0.0],
    );
    let g = scene_stroke_geometry(&n).expect("geometry");
    assert!(g.fill_d.contains("M 100 0"), "{}", g.fill_d);
    // The start falls back to the round cap: a half circle behind 0,0.
    assert!(g.fill_d.contains("M 0 1"), "{}", g.fill_d);
    assert!(g.stroke_d.starts_with("M 0 0 L 90.5 0"), "{}", g.stroke_d);
}

#[test]
fn svg_paths_are_fitted_to_the_node_box() {
    let mut n = payload(
        &format!(
            r#"{{"type":"path","id":"p","d":"M10 10 L110 60","width":200,"height":100,{STROKE}}}"#
        ),
        [0.0, 0.0, 200.0, 100.0],
    );
    n.w = 200.0;
    n.h = 100.0;
    let g = scene_stroke_geometry(&n).expect("geometry");
    // 100 × 50 of path data stretched to 200 × 100: the end lands at 200,100.
    assert!(g.fill_d.contains("M 200 100"), "{}", g.fill_d);
    assert!(g.stroke_d.starts_with("M 0 0"), "{}", g.stroke_d);
}

#[test]
fn closed_outlines_have_no_ends() {
    let n = payload(
        &format!(
            r#"{{"type":"path","id":"p","d":"M0 0 L40 0 L40 40 Z","width":40,"height":40,{STROKE}}}"#
        ),
        [0.0, 0.0, 40.0, 40.0],
    );
    assert!(scene_stroke_geometry(&n).is_none());
}

const TAPERED: &str = r##""stroke":{"thickness":10,"cap":"none","widthProfile":{"preset":"taper_end"},"fill":[{"type":"solid","color":"#000000"}]}"##;

/// The `y` extent of the outline's vertices near `x`.
fn half_height_near(d: &str, x: f32) -> f32 {
    let nums: Vec<f32> = d
        .split(|c: char| c.is_ascii_alphabetic() || c.is_whitespace())
        .filter(|t| !t.is_empty())
        .map(|t| t.parse().unwrap())
        .collect();
    nums.chunks(2)
        .filter(|p| (p[0] - x).abs() < 0.01)
        .map(|p| p[1].abs())
        .fold(0.0, f32::max)
}

#[test]
fn a_width_profile_is_a_filled_outline_and_a_uniform_one_is_nothing() {
    let n = payload(
        &format!(r#"{{"type":"line","id":"l","x":0,"y":0,"x2":100,"y2":0,{TAPERED}}}"#),
        [0.0, 0.0, 100.0, 0.0],
    );
    let g = scene_stroke_geometry(&n).expect("geometry");
    assert!(g.stroke_d.is_empty() && g.arms_d.is_empty(), "a fill only");
    assert!(half_height_near(&g.fill_d, 0.0) > 4.99, "{}", g.fill_d);
    assert!(half_height_near(&g.fill_d, 100.0) < 0.01, "{}", g.fill_d);
    assert!(
        g.head_hits.is_empty(),
        "nothing is wider than the base stroke"
    );
    let swell = payload(
        r##"{"type":"line","id":"l","x":0,"y":0,"x2":100,"y2":0,"stroke":{"thickness":10,"widthProfile":{"preset":"custom","points":[{"t":0,"width":1},{"t":0.5,"width":2},{"t":1,"width":1}]}}}"##,
        [0.0, 0.0, 100.0, 0.0],
    );
    let g = scene_stroke_geometry(&swell).expect("geometry");
    assert!(!g.head_hits.is_empty(), "the wide middle is hit-testable");

    let uniform = payload(
        r##"{"type":"line","id":"l","x":0,"y":0,"x2":100,"y2":0,"stroke":{"thickness":10,"widthProfile":{"preset":"uniform"}}}"##,
        [0.0, 0.0, 100.0, 0.0],
    );
    assert!(scene_stroke_geometry(&uniform).is_none());
    let ones = payload(
        r##"{"type":"line","id":"l","x":0,"y":0,"x2":100,"y2":0,"stroke":{"thickness":10,"widthProfile":{"preset":"custom","points":[{"t":0,"width":1},{"t":1,"width":1}]}}}"##,
        [0.0, 0.0, 100.0, 0.0],
    );
    assert!(scene_stroke_geometry(&ones).is_none());
}

#[test]
fn a_profile_follows_open_and_closed_paths_and_keeps_arrowheads() {
    let open = payload(
        &format!(
            r#"{{"type":"path","id":"p","d":"M0 0 L100 0","width":100,"height":0,{TAPERED}}}"#
        ),
        [0.0, 0.0, 100.0, 0.0],
    );
    assert!(scene_stroke_geometry(&open).is_some());
    let closed = payload(
        &format!(
            r#"{{"type":"path","id":"p","d":"M0 0 L40 0 L40 40 Z","width":40,"height":40,{TAPERED}}}"#
        ),
        [0.0, 0.0, 40.0, 40.0],
    );
    let g = scene_stroke_geometry(&closed).expect("closed path outline");
    assert!(g.fill_d.contains(" A "), "round joins at the corners");

    let arrow = payload(
        r##"{"type":"line","id":"l","x":0,"y":0,"x2":100,"y2":0,"stroke":{"thickness":4,"strokeEnd":"triangle_arrow","widthProfile":{"preset":"taper_start"}}}"##,
        [0.0, 0.0, 100.0, 0.0],
    );
    let g = scene_stroke_geometry(&arrow).expect("geometry");
    assert!(
        g.fill_d.contains("M 100 0 L"),
        "the head's tip: {}",
        g.fill_d
    );
}

#[test]
fn shapes_that_are_not_lines_or_paths_ignore_a_profile() {
    let rect = payload(
        r##"{"type":"rectangle","id":"l","x":0,"y":0,"width":50,"height":50,"stroke":{"thickness":4,"widthProfile":{"preset":"taper_end"}}}"##,
        [0.0, 0.0, 50.0, 50.0],
    );
    assert!(scene_stroke_geometry(&rect).is_none());
}
