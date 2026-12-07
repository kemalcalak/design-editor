//! Variable-width strokes (#389) from the document through the scene to
//! every export: SVG and the structured HTML write the outlined fill, the
//! canvas painter draws that same fill (so PNG / PDF match), and PPTX
//! writes the line at its average width and says so.

use de_editor_core::EditorState;
use de_editor_ui::layout_scene::{LayoutScene, SceneNode};

fn doc() -> jian_ops_schema::PenDocument {
    let stroke = |profile: serde_json::Value| {
        serde_json::json!({
            "thickness": 10, "cap": "none", "widthProfile": profile,
            "fill": [{ "type": "solid", "color": "#112233" }],
        })
    };
    serde_json::from_value(serde_json::json!({
        "version": "1.0",
        "children": [{
            "type": "frame", "id": "board", "x": 0, "y": 0, "width": 400, "height": 300,
            "layout": "none",
            "children": [
                { "type": "line", "id": "taper", "x": 20, "y": 40, "x2": 300, "y2": 0,
                  "stroke": stroke(serde_json::json!({ "preset": "taper_end" })) },
                { "type": "path", "id": "swell", "x": 20, "y": 120, "width": 300,
                  "height": 80, "d": "M0 40 C100 -40 200 120 300 40",
                  "stroke": stroke(serde_json::json!({ "preset": "custom", "points": [
                      { "t": 0, "width": 0.2 }, { "t": 0.5, "width": 1.6 }, { "t": 1, "width": 0.2 }
                  ] })) },
                { "type": "line", "id": "plain", "x": 20, "y": 260, "x2": 300, "y2": 0,
                  "stroke": { "thickness": 10, "cap": "none",
                              "fill": [{ "type": "solid", "color": "#112233" }] } },
            ],
        }],
    }))
    .expect("doc")
}

fn scene() -> LayoutScene {
    de_pen_loader::editor_state_to_layout_scene(&EditorState::from_document(doc()))
}

fn node<'a>(scene: &'a LayoutScene, id: &str) -> &'a SceneNode {
    scene.pages[0].find(id).expect(id)
}

#[test]
fn svg_writes_the_outlined_fill_instead_of_a_stroke() {
    let scene = scene();
    for id in ["taper", "swell"] {
        let outline = &node(&scene, id)
            .stroke_geometry
            .as_deref()
            .expect(id)
            .fill_d;
        let svg = de_editor_ui::svg_export::serialize_node_svg(&scene, id).expect("svg");
        assert!(svg.contains(outline.as_str()), "{id}: {svg}");
        assert!(!svg.contains("<line"), "{id}: {svg}");
        assert!(svg.contains(r#"fill="rgb(17,34,51)""#), "{id}: {svg}");
        assert!(svg.contains(r#"fill-rule="nonzero""#), "{id}: {svg}");
        // No path of the node is stroked with the base width.
        assert!(!svg.contains("stroke-width"), "{id}: {svg}");
    }
    // A plain line of the same width is still a stroked <line>.
    let svg = de_editor_ui::svg_export::serialize_node_svg(&scene, "plain").expect("svg");
    assert!(
        svg.contains("<line") && svg.contains("stroke-width"),
        "{svg}"
    );
}

#[test]
fn the_structured_html_inlines_the_same_outline() {
    let scene = scene();
    let body =
        crate::export_html_structured::board_slide_markup(&scene.pages[0], "board", "B".into())
            .expect("markup")
            .body;
    for id in ["taper", "swell"] {
        let outline = &node(&scene, id).stroke_geometry.as_deref().unwrap().fill_d;
        assert!(body.contains(outline.as_str()), "{id}: {body}");
    }
}

#[test]
fn the_outline_stays_inside_its_layer_bounds_so_it_is_never_clipped() {
    let scene = scene();
    let swell = node(&scene, "swell");
    let reach = de_editor_ui::scene_bounds::stroke_geometry_reach(
        swell.stroke_geometry.as_deref().unwrap(),
        10.0,
    );
    // The middle of the swell is 1.6 times the base width: 8 px a side.
    assert!(reach >= 8.0, "reach {reach}");
    // A plain stroke needs only half its width.
    assert!(
        node(&scene, "plain").stroke_geometry.is_none(),
        "no geometry for a plain line"
    );
}

#[test]
fn pptx_writes_the_average_width_and_lists_a_warning() {
    let state = EditorState::from_document(doc());
    let (bytes, summary) = crate::export_pptx::build_deck_pptx(&state).expect("deck");
    assert!(!bytes.is_empty());
    let warnings = summary.warnings.join(" | ");
    assert!(warnings.contains("\"taper\""), "{warnings}");
    assert!(warnings.contains("average width"), "{warnings}");
    assert!(!warnings.contains("\"plain\""), "{warnings}");
    // A path is rastered by the painter, which draws the outline itself.
    assert!(!warnings.contains("\"swell\""), "{warnings}");
    assert_eq!(summary.raster_fallbacks, 1, "only the path is a picture");
}

#[test]
fn the_pptx_width_is_the_profile_mean_and_heads_do_not_count() {
    use de_editor_ui::layout_scene::NodeKind;
    let doc: jian_ops_schema::PenDocument = serde_json::from_value(serde_json::json!({
        "version": "1.0",
        "children": [{
            "type": "frame", "id": "board", "x": 0, "y": 0, "width": 400, "height": 300,
            "layout": "none",
            "children": [{ "type": "line", "id": "arrow", "x": 20, "y": 40, "x2": 300, "y2": 0,
              "stroke": { "thickness": 10, "strokeEnd": "triangle_arrow",
                          "widthProfile": { "preset": "taper_end" },
                          "fill": [{ "type": "solid", "color": "#112233" }] } }],
        }],
    }))
    .expect("doc");
    let state = EditorState::from_document(doc);
    let widths = super::line_style::profile_widths(&state);
    assert!((widths["arrow"] - 5.0).abs() < 0.05, "{widths:?}");
    let scene = de_pen_loader::editor_state_to_layout_scene(&state);
    let arrow = node(&scene, "arrow");
    assert_eq!(arrow.kind, NodeKind::Line);
    assert_eq!(
        super::line_style::variable_width_average(arrow, &widths),
        Some(widths["arrow"])
    );
    let full = self::scene();
    let plain = node(&full, "plain");
    assert_eq!(
        super::line_style::variable_width_average(plain, &widths),
        None
    );
}
