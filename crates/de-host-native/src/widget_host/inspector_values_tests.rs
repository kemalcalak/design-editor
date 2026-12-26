//! What the property panel says about sizes, strokes and labels it did not
//! write itself (#402), and that a press on it changes only what it names.

use super::inspector_tests::*;
use super::WidgetHostNative;
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::interaction_edit::InteractionMenuTarget;
use de_editor_core::{EditorCommand, NodeId, PropertyFocus};
use de_editor_ui::widgets::property_panel_action::SizingMode;
use de_editor_ui::widgets::PropertyPanelAction as A;
use de_editor_ui::Point2D;
use serde_json::{json, Value};

/// Put `nodes` beside the fixture's own and select the first.
fn with_nodes(nodes: Value, check: impl Fn(&mut WidgetHostNative)) {
    both("dot", |host| {
        let first = nodes[0]["id"].as_str().expect("id").to_string();
        for node in nodes.as_array().expect("nodes") {
            let node = serde_json::from_value(node.clone()).expect("node parses");
            host.editor_state_mut().active_children_mut().push(node);
        }
        host.editor_state_mut().mark_document_changed();
        host.editor_state_mut()
            .set_single_selection(NodeId::new(first));
        host.mark_paint_dirty_for_test();
        check(host);
    });
}

fn modes(host: &WidgetHostNative) -> [SizingMode; 2] {
    let snapshot = &panel(host).0.snapshot;
    let of = |fill, hug| match (fill, hug) {
        (true, _) => SizingMode::Fill,
        (_, true) => SizingMode::Hug,
        _ => SizingMode::Fixed,
    };
    [
        of(snapshot.size_fill_width, snapshot.size_hug_width),
        of(snapshot.size_fill_height, snapshot.size_hug_height),
    ]
}

/// The size a node takes on the canvas.
fn laid_out(host: &mut WidgetHostNative, id: &str) -> (f32, f32) {
    host.refresh_layout_scene();
    let bounds = host
        .layout_scene
        .active_page()
        .and_then(|page| page.find(id))
        .expect("laid out")
        .aggregate_bounds();
    (bounds.size.x, bounds.size.y)
}

#[test]
fn a_frame_without_a_width_hugs_until_fixed_is_picked() {
    let frame = json!([{"type":"frame","id":"free","x":500,"y":0,"height":40,
        "layout":"horizontal","children":[{"type":"rectangle","id":"in","width":90,"height":20}]}]);
    with_nodes(frame, |host| {
        assert_eq!(modes(host), [SizingMode::Hug, SizingMode::Fixed]);
        let (w, _) = laid_out(host, "free");
        let before = undos(host);
        pick_sizing(host, true, SizingMode::Hug);
        assert_eq!(undos(host), before, "it hugs already");
        pick_sizing(host, true, SizingMode::Fixed);
        assert_eq!(node(host, "free")["width"], json!(w as f64));
        assert_eq!(undos(host), before + 1);
        assert_eq!(modes(host)[0], SizingMode::Fixed);
        pick_sizing(host, true, SizingMode::Fixed);
        assert_eq!(undos(host), before + 1, "the number is written already");
        assert!(host.apply_undo());
        assert!(node(host, "free").get("width").is_none());
    });
}

#[test]
fn a_text_says_what_its_growth_does_and_fixed_holds_it() {
    let text = json!([{"type":"text","id":"label","x":500,"y":0,"content":"Two words",
        "fontSize":16,"textGrowth":"auto","width":300}]);
    with_nodes(text, |host| {
        assert_eq!(modes(host), [SizingMode::Hug, SizingMode::Hug]);
        let size = laid_out(host, "label");
        let before = undos(host);
        pick_sizing(host, false, SizingMode::Fixed);
        assert_eq!(undos(host), before + 1);
        assert_eq!(modes(host), [SizingMode::Fixed, SizingMode::Fixed]);
        let held = laid_out(host, "label");
        assert!((held.0 - size.0).abs() < 1.0, "{held:?} was {size:?}");
        assert!((held.1 - size.1).abs() < 1.0, "{held:?} was {size:?}");
        pick_sizing(host, false, SizingMode::Hug);
        assert_eq!(modes(host), [SizingMode::Fixed, SizingMode::Hug]);
        pick_sizing(host, true, SizingMode::Hug);
        assert_eq!(modes(host), [SizingMode::Hug, SizingMode::Hug]);
        for _ in 0..3 {
            assert!(host.apply_undo());
        }
        assert_eq!(node(host, "label")["textGrowth"], json!("auto"));
        assert_eq!(node(host, "label")["width"], json!(300.0));
    });
}

#[test]
fn a_line_and_a_note_offer_no_sizing_mode() {
    for one in [
        json!([{"type":"line","id":"rule","x":500,"y":0,"x2":600,"y2":0,
            "stroke":{"thickness":2,"fill":[{"type":"solid","color":"#000000"}]}}]),
        json!([{"type":"note","id":"memo","x":500,"y":0,"width":240,"height":160,"content":"hi"}]),
    ] {
        with_nodes(one, |host| {
            assert!(!offers(host, |action| matches!(
                action,
                A::ToggleInteractionMenu(InteractionMenuTarget::Sizing { .. })
            )));
            let before = undos(host);
            host.apply_property_action(A::SetSizing {
                width: true,
                mode: SizingMode::Fill,
            });
            assert_eq!(undos(host), before);
        });
    }
}

#[test]
fn a_gradient_stroke_of_width_zero_is_a_stroke() {
    let rect = json!([{"type":"rectangle","id":"edge","x":500,"y":0,"width":80,"height":40,
        "stroke":{"thickness":0,"fill":[{"type":"linear_gradient","angle":90,"stops":[
            {"offset":0,"color":"#FF0000"},{"offset":1,"color":"#0000FF"}]}]}}]);
    with_nodes(rect, |host| {
        let before = node(host, "edge")["stroke"].clone();
        assert!(offers(host, |a| *a == A::RemoveStroke));
        assert!(!offers(host, |a| *a == A::AddStroke));
        type_into(host, PropertyFocus::StrokeWidth, "3");
        let after = node(host, "edge")["stroke"].clone();
        assert_eq!(after["fill"], before["fill"], "its paint stays its own");
        assert_eq!(after["thickness"], json!(3.0));
    });
}

#[test]
fn passing_through_a_field_writes_nothing() {
    let nodes = json!([{"type":"frame","id":"shell","x":500.4,"y":0.4,"width":300,"height":200,
        "layout":"vertical","children":[
            {"type":"frame","id":"wide","width":"fill_container","height":"fit_content",
             "layout":"horizontal","children":[
                {"type":"rectangle","id":"bit","width":10.4,"height":10.4,"rotation":12.4,
                 "cornerRadius":2.4,"opacity":0.333}]}]}]);
    with_nodes(nodes, |host| {
        for (id, fields) in [
            ("wide", &[PropertyFocus::SizeW, PropertyFocus::SizeH][..]),
            (
                "shell",
                &[PropertyFocus::PositionX, PropertyFocus::PositionY],
            ),
            (
                "bit",
                &[
                    PropertyFocus::SizeW,
                    PropertyFocus::Rotation,
                    PropertyFocus::PositionR,
                    PropertyFocus::Opacity,
                ],
            ),
        ] {
            host.editor_state_mut()
                .set_single_selection(NodeId::new(id));
            let (before, steps) = (node(host, "shell"), undos(host));
            for focus in fields {
                let field = scan(host, |panel, rect, p| {
                    panel.hit_test(rect, p) == Some(*focus)
                        && panel.hit_test_action(rect, p).is_none()
                });
                click(host, field);
                assert_eq!(host.editor_state().ui.property_focus, Some(*focus));
                assert!(host.apply_send());
                assert_eq!(node(host, "shell"), before, "{focus:?} of {id}");
                assert_eq!(undos(host), steps, "{focus:?} of {id}");
            }
        }
        // The same number typed over is still an edit.
        host.editor_state_mut()
            .set_single_selection(NodeId::new("wide"));
        type_into(host, PropertyFocus::SizeW, "120");
        assert_eq!(node(host, "shell")["children"][0]["width"], json!(120.0));
    });
}

/// A field shows a rounded or resolved number. Typing that number is an edit
/// like any other; only a field nobody typed in writes nothing.
#[test]
fn typing_the_number_a_field_shows_writes_it() {
    let nodes = json!([{"type":"frame","id":"shell","x":500.4,"y":0.4,"width":300,"height":200,
        "layout":"vertical","children":[
            {"type":"rectangle","id":"wide","width":"fill_container","height":20}]}]);
    with_nodes(nodes, |host| {
        type_into(host, PropertyFocus::PositionX, "500");
        assert_eq!(node(host, "shell")["x"], json!(500.0));
        host.editor_state_mut()
            .set_single_selection(NodeId::new("wide"));
        type_into(host, PropertyFocus::SizeW, "300");
        assert_eq!(
            node(host, "shell")["children"][0]["width"],
            json!(300.0),
            "a Fill width is pinned by typing what it measures"
        );
        // A letter taken back leaves the text as it was, but it was edited.
        host.editor_state_mut()
            .set_single_selection(NodeId::new("shell"));
        let field = scan(host, |panel, rect, p| {
            panel.hit_test(rect, p) == Some(PropertyFocus::PositionY)
                && panel.hit_test_action(rect, p).is_none()
        });
        click(host, field);
        assert!(host.apply_text('7'));
        assert!(host.apply_backspace());
        assert!(host.apply_send());
        assert_eq!(node(host, "shell")["y"], json!(0.0));
    });
}

/// Cmd+G makes a group with no size: its layers keep their coordinates.
#[test]
fn a_plain_group_has_no_size_to_set() {
    let nodes = json!([
        {"type":"group","id":"pair","children":[
            {"type":"rectangle","id":"a","x":500,"y":900,"width":80,"height":40},
            {"type":"rectangle","id":"b","x":700,"y":900,"width":80,"height":40}]}]);
    with_nodes(nodes, |host| {
        assert!(!offers(host, |action| matches!(
            action,
            A::ToggleInteractionMenu(InteractionMenuTarget::Sizing { .. })
        )));
        let snapshot = &panel(host).0.snapshot;
        assert_eq!(
            [snapshot.x, snapshot.y, snapshot.width, snapshot.height],
            [500, 900, 280, 40]
        );
    });
}

/// Nothing on the canvas to freeze: 0 would only hide the node for good.
#[test]
fn fixed_is_not_written_where_the_canvas_has_no_size() {
    let nodes = json!([{"type":"frame","id":"empty","x":500,"y":0,"height":40,
        "layout":"vertical","children":[]}]);
    with_nodes(nodes, |host| {
        assert_eq!(laid_out(host, "empty").0, 0.0);
        let (before, steps) = (node(host, "empty"), undos(host));
        pick_sizing(host, true, SizingMode::Fixed);
        assert_eq!(node(host, "empty"), before);
        assert_eq!(undos(host), steps);
    });
}

#[test]
fn a_form_control_names_and_takes_a_sizing_mode() {
    for kind in ["text_area", "select", "switch", "slider", "progress"] {
        let nodes = json!([{"type":"frame","id":"form","x":500,"y":0,"width":300,"height":200,
            "layout":"vertical","children":[
                {"type":kind,"id":"control","width":"fill_container","height":30}]}]);
        with_nodes(nodes, |host| {
            host.editor_state_mut()
                .set_single_selection(NodeId::new("control"));
            assert_eq!(modes(host), [SizingMode::Fill, SizingMode::Fixed], "{kind}");
            pick_sizing(host, true, SizingMode::Fixed);
            assert_eq!(node(host, "control")["width"], json!(300.0), "{kind}");
            pick_sizing(host, true, SizingMode::Fill);
            assert_eq!(node(host, "control")["width"], json!("fill_container"));
        });
    }
}

#[test]
fn the_chat_pill_takes_the_letters_from_component_search() {
    both("row", |host| {
        host.apply_toggle_component_browser();
        assert!(host.apply_text('b'));
        let search = host
            .editor_state()
            .editor_ui
            .component_browser_search
            .clone();
        let pill = host.ai_chat_rect(W, H).expect("the composer is on show");
        let at = Point2D::new(
            pill.origin.x + pill.size.x / 2.0,
            pill.origin.y + pill.size.y / 2.0,
        );
        host.apply_press(at.x, at.y, W, H);
        host.apply_release_with_viewport(W, H);
        assert!(host.editor_state().chat.focused);
        assert!(host.apply_text('x'));
        let state = host.editor_state();
        assert_eq!(state.editor_ui.component_browser_search, search);
        assert_eq!(state.chat.input.text(), "x");
    });
}

#[test]
fn going_to_the_agent_tab_releases_the_hidden_search() {
    both("row", |host| {
        host.apply_toggle_component_browser();
        assert!(host.editor_state_mut().editor_ui.enter_chat_tab());
        assert!(
            !host
                .editor_state()
                .editor_ui
                .component_browser_search_focused
        );
        host.apply_toggle_component_browser();
        host.apply_toggle_chat();
        assert!(
            !host
                .editor_state()
                .editor_ui
                .component_browser_search_focused
        );
    });
}

/// On real font metrics no field or row label is cut at the panel's default
/// width, beside "Mixed" too. Russian has no shorter word for opacity; the
/// stroke cells were always cut in some languages. Both show whole on hover.
#[test]
fn labels_fit_the_inspector_or_are_shown_whole_on_hover() {
    use crate::widget_host::stroke_ends_width_tests::width_depends_on_installed_fonts;
    use de_editor_ui::widgets::property_panel_cut_labels::last_paint;
    use de_editor_ui::widgets::property_panel_sections::PropertyLabels;
    let mut cut = Vec::new();
    for density in [ChromeDensity::Compact, ChromeDensity::Comfortable] {
        for locale in de_editor_core::Locale::ALL {
            if width_depends_on_installed_fonts(locale) {
                continue;
            }
            let mut host = host(density, "row");
            host.editor_state_mut().editor_ui.locale = locale;
            let l = PropertyLabels::for_editor_ui(&host.editor_state().editor_ui);
            let cells = [
                l.stroke_cap_none,
                l.stroke_round,
                l.stroke_cap_square,
                l.stroke_join_miter,
                l.stroke_join_bevel,
                l.stroke_dash_solid,
                l.stroke_dash_dashed,
                l.stroke_dash_dotted,
            ];
            for corners in [json!(4), json!([1, 2, 3, 4])] {
                let patch = json!({"cornerRadius": corners, "gap": 24, "padding": 24, "stroke":
                    {"thickness": 1, "fill": [{"type":"solid","color":"#000000"}]}});
                assert!(host.editor_state_mut().apply(EditorCommand::PatchNodeData {
                    node_id: NodeId::new("row"),
                    patch_json: patch.to_string(),
                    page_id: None,
                }));
                paint(&mut host);
                cut.extend(
                    last_paint()
                        .into_iter()
                        .filter(|label| !cells.contains(&label.as_str()))
                        .map(|label| format!("{density:?} {locale:?} {label}")),
                );
            }
        }
    }
    cut.dedup();
    assert_eq!(cut, ["Compact Ru Непрозрачность"]);

    let mut host = host(ChromeDensity::Compact, "row");
    host.editor_state_mut().editor_ui.locale = de_editor_core::Locale::Ru;
    paint(&mut host);
    let opacity = scan(&host, |panel, rect, p| {
        panel.hit_test(rect, p) == Some(PropertyFocus::Opacity)
    });
    host.apply_cursor_move(opacity.x, opacity.y);
    let hover = |host: &WidgetHostNative| {
        let ui = &host.editor_state().editor_ui;
        ui.inspector_sections.cut_label_hover
    };
    let index = hover(&host).expect("the cut label is under the pointer");
    assert_eq!(last_paint()[index], "Непрозрачность");
    host.apply_cursor_move(400.0, 700.0);
    assert_eq!(hover(&host), None);
}

fn paint(host: &mut WidgetHostNative) {
    use de_editor_ui::widgets::{PaintCx, Widget};
    let (panel, rect) = panel(host);
    let mut backend = crate::backend::NativeBackend::with_dpi(1.0);
    let mut surface = skia_safe::surfaces::raster_n32_premul((8, 8)).expect("surface");
    let mut frame = crate::backend::NativeFrameBackend::new(&mut backend, surface.canvas());
    let mut cx = PaintCx {
        backend: &mut frame,
    };
    panel.paint(&mut cx, rect);
}

/// Cmd+G's group is as large as its layers: W and H are shown and take no
/// caret. Its position is its own to change.
#[test]
fn a_group_sized_by_its_layers_shows_its_size_read_only() {
    let inside = json!([{"type":"rectangle","id":"in","x":500,"y":10,"width":90,"height":20}]);
    for kind in ["group", "boolean"] {
        let mut one = json!([{"type":kind,"id":"wrap","children":inside}]);
        if kind == "boolean" {
            one[0]["operation"] = json!("union");
        }
        with_nodes(one, |host| {
            let editable = |focus| {
                find(host, |panel, rect, p| {
                    panel.hit_test(rect, p) == Some(focus)
                })
                .is_some()
            };
            assert!(!editable(PropertyFocus::SizeW), "{kind}");
            assert!(!editable(PropertyFocus::SizeH), "{kind}");
            assert!(editable(PropertyFocus::PositionX), "{kind}");
            assert!(!offers(host, |action| matches!(
                action,
                A::ToggleInteractionMenu(InteractionMenuTarget::Sizing { .. })
            )));
        });
    }
    let own = json!([{"type":"group","id":"own","x":500,"y":0,"width":90,"height":20,
        "children":inside}]);
    with_nodes(own, |host| {
        type_into(host, PropertyFocus::SizeW, "300");
        assert_eq!(node(host, "own")["width"], json!(300.0));
    });
}
