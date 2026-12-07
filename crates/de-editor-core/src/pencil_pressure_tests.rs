use super::*;
use crate::pen_node_ext::PenNodeExt;
use crate::render_backend::Point2D;
use crate::test_support::state_with;
use crate::walkers::find_node;
use jian_ops_schema::node::PenNode;
use jian_ops_schema::style::StrokeWidthPreset;

fn straight(n: usize) -> Vec<(f64, f64)> {
    (0..n).map(|i| (i as f64 * 2.0, 0.0)).collect()
}

#[test]
fn a_mouse_reads_one_everywhere_and_writes_no_profile() {
    assert_eq!(profile_from_pressure(&straight(20), &[1.0; 20]), None);
    assert_eq!(profile_from_pressure(&straight(20), &[0.5; 20]), None);
}

#[test]
fn rising_pressure_widens_the_stroke_from_start_to_end() {
    let pressure: Vec<f32> = (0..30).map(|i| i as f32 / 29.0).collect();
    let profile = profile_from_pressure(&straight(30), &pressure).expect("profile");
    assert_eq!(profile.preset, StrokeWidthPreset::Custom);
    let stops = profile.stops();
    let (first, last) = (stops[0], stops[stops.len() - 1]);
    assert_eq!((first.t, last.t), (0.0, 1.0));
    assert!(first.width < 0.7, "light start: {}", first.width);
    assert!(last.width > 2.8, "firm end: {}", last.width);
    assert!(
        stops.windows(2).all(|p| p[1].width >= p[0].width - 0.01),
        "pressure only rises, so the width never falls: {stops:?}"
    );
}

#[test]
fn the_factor_is_bounded_and_unusable_input_is_refused() {
    assert_eq!(pressure_factor(0.0), PRESSURE_MIN_FACTOR);
    assert_eq!(pressure_factor(7.0), PRESSURE_MIN_FACTOR + PRESSURE_SPAN);
    assert_eq!(profile_from_pressure(&straight(5), &[0.1, 0.9]), None);
    assert_eq!(profile_from_pressure(&[(0.0, 0.0)], &[0.5]), None);
    let still = vec![(3.0, 3.0); 4];
    assert_eq!(profile_from_pressure(&still, &[0.0, 0.3, 0.6, 1.0]), None);
}

fn draw(s: &mut crate::EditorState, pressures: &[Option<f32>]) {
    s.set_pointer_pressure(pressures[0]);
    s.begin_pencil_stroke(Point2D::new(0.0, 0.0));
    for (i, p) in pressures.iter().enumerate().skip(1) {
        s.set_pointer_pressure(*p);
        s.extend_pencil_stroke(Point2D::new(i as f32 * 6.0, (i as f32 * 0.4).sin() * 10.0));
    }
}

#[test]
fn a_pen_stroke_commits_a_pressure_profile_and_a_mouse_stroke_does_not() {
    let mut s = state_with(vec![]);
    let mut next_id = 1u64;
    let pen: Vec<Option<f32>> = (0..40).map(|i| Some(0.1 + i as f32 / 50.0)).collect();
    draw(&mut s, &pen);
    let id = s.finish_pencil_stroke(&mut next_id).expect("path");
    let Some(PenNode::Path(path)) = find_node(s.active_children(), &id) else {
        panic!("path");
    };
    let profile = path
        .stroke
        .as_ref()
        .and_then(|stroke| stroke.width_profile.as_deref())
        .expect("a pen's pressure is a width profile");
    assert_eq!(profile.preset, StrokeWidthPreset::Custom);

    draw(&mut s, &[None; 40]);
    let id = s.finish_pencil_stroke(&mut next_id).expect("path");
    let Some(PenNode::Path(path)) = find_node(s.active_children(), &id) else {
        panic!("path");
    };
    assert!(
        path.stroke
            .as_ref()
            .is_some_and(|stroke| stroke.width_profile.is_none()),
        "mouse input stays uniform"
    );
    assert_eq!(s.active_children()[0].id_str(), id.as_str());
}
