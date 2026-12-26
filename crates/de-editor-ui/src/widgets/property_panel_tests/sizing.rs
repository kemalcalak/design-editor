//! Size / layout geometry tests — fill + hug sizing keeping their
//! numeric inputs, the single shorthand padding input, and the
//! Layout section's alignment grid, menu and sizing modes.
//!
//! Split out of `property_panel_tests.rs` to keep both files under
//! the design-editor 800-line cap.

use crate::widgets::property_panel::{PropertyPanel, PropertyPanelAction};
use crate::widgets::property_panel_sections as sections;
use crate::widgets::property_panel_test_support::{state_from, visible_for, CountingBackend};
use crate::widgets::{PaintCx, Widget};
use crate::{Point2D, Rect};
use de_editor_core::NodeId;

#[test]
fn fill_width_keeps_both_numeric_inputs_visible_and_hittable() {
    use de_editor_core::PropertyFocus;
    let fill = {
        let mut s = state_from(
            r##"{ "version": "1.0.0", "children": [
                  {"type":"frame","id":"ff","name":"Frame",
                   "x":40,"y":40,"width":"fill_container","height":240,
                   "layout":"vertical","children":[]}
            ]}"##,
        );
        s.set_single_selection(NodeId::new("ff"));
        PropertyPanel::for_selection(&s).expect("fill-width frame panel")
    };
    assert!(fill.snapshot.size_fill_width, "width sizing should be fill");
    let rect = Rect {
        origin: Point2D::new(0.0, 0.0),
        size: Point2D::new(280.0, 1200.0),
    };
    let fill_rects = sections::editable_input_rects(
        rect,
        visible_for(&fill),
        &fill.snapshot.fills,
        &fill.snapshot.effects,
    );
    for focus in [PropertyFocus::SizeW, PropertyFocus::SizeH] {
        let target = fill_rects
            .iter()
            .find(|(candidate, _)| *candidate == focus)
            .map(|(_, rect)| *rect)
            .expect("fill sizing must keep the numeric input");
        let center = Point2D::new(
            target.origin.x + target.size.x / 2.0,
            target.origin.y + target.size.y / 2.0,
        );
        assert_eq!(fill.hit_test(rect, center), Some(focus));
    }
}

#[test]
fn both_dimensions_fill_keep_the_size_input_row() {
    use de_editor_core::PropertyFocus;
    let rect = Rect {
        origin: Point2D::new(0.0, 0.0),
        size: Point2D::new(280.0, 1200.0),
    };
    let panel_for = |w: &str, h: &str| {
        let json = format!(
            r##"{{ "version": "1.0.0", "children": [
                  {{"type":"frame","id":"ff","name":"Frame",
                   "x":40,"y":40,"width":{w},"height":{h},
                   "layout":"vertical","children":[]}}
            ]}}"##
        );
        let mut s = state_from(&json);
        s.set_single_selection(NodeId::new("ff"));
        PropertyPanel::for_selection(&s).expect("frame panel")
    };
    let chk_y = |p: &PropertyPanel| {
        sections::action_button_rects_with_fill_picker(
            rect,
            visible_for(p),
            &p.snapshot.effects,
            &p.snapshot.fills,
            &p.snapshot.interactions,
            false,
            0,
            false,
            false,
            false,
            false,
            false,
        )
        .into_iter()
        .find(|(a, _)| matches!(a, PropertyPanelAction::SetFlexLayout(_)))
        .map(|(_, r)| r.origin.y)
        .expect("direction segments")
    };
    let one = panel_for("\"fill_container\"", "240");
    let both = panel_for("\"fill_container\"", "\"fill_container\"");
    assert!(one.snapshot.size_fill_width && both.snapshot.size_fill_height);
    assert!(
        (chk_y(&one) - chk_y(&both)).abs() < 0.01,
        "the rows below must not jump when both axes use fill"
    );
    let both_inputs = sections::editable_input_rects(
        rect,
        visible_for(&both),
        &both.snapshot.fills,
        &both.snapshot.effects,
    );
    for focus in [PropertyFocus::SizeW, PropertyFocus::SizeH] {
        assert!(
            both_inputs.iter().any(|(candidate, _)| *candidate == focus),
            "both fill axes must still emit the numeric hit rect"
        );
    }
}

#[test]
fn fill_and_hug_inputs_paint_snapshot_size_and_numeric_commit_makes_fixed() {
    use de_editor_core::PropertyFocus;
    let mut state = state_from(
        r##"{ "version": "1.0.0", "children": [
              {"type":"frame","id":"ff","name":"Frame",
               "x":40,"y":40,"width":"fill_container","height":"fit_content",
               "layout":"vertical","children":[
                 {"type":"rectangle","id":"child","x":0,"y":0,
                  "width":180,"height":90}
               ]}
        ]}"##,
    );
    state.set_single_selection(NodeId::new("ff"));
    let panel = PropertyPanel::for_selection(&state).expect("fill/hug frame panel");
    assert_eq!((panel.snapshot.width, panel.snapshot.height), (180, 90));
    assert!(panel.snapshot.size_fill_width && panel.snapshot.size_hug_height);

    let mut backend = CountingBackend::default();
    let mut cx = PaintCx {
        backend: &mut backend,
    };
    panel.paint(
        &mut cx,
        Rect {
            origin: Point2D::ZERO,
            size: Point2D::new(280.0, 1200.0),
        },
    );
    assert!(backend.texts.iter().any(|text| text == "180"));
    assert!(backend.texts.iter().any(|text| text == "90"));
    assert!(state.commit_property_edit(PropertyFocus::SizeW, 220.0));
    assert!(state.commit_property_edit(PropertyFocus::SizeH, 130.0));
    let fixed = PropertyPanel::for_selection(&state).expect("fixed frame panel");
    assert_eq!((fixed.snapshot.width, fixed.snapshot.height), (220, 130));
    assert!(!fixed.snapshot.size_fill_width && !fixed.snapshot.size_hug_height);
}

#[test]
fn padding_is_one_shorthand_input_whatever_the_values() {
    use de_editor_core::PropertyFocus;
    let rect = Rect {
        origin: Point2D::new(0.0, 0.0),
        size: Point2D::new(280.0, 1200.0),
    };
    let padding = |padding: &str| {
        let json = format!(
            r##"{{ "version": "1.0.0", "children": [
                  {{"type":"frame","id":"f","name":"F","x":0,"y":0,
                   "width":300,"height":200,"layout":"vertical",
                   "padding":{padding},"children":[]}}
            ]}}"##
        );
        let mut s = state_from(&json);
        s.set_single_selection(NodeId::new("f"));
        let panel = PropertyPanel::for_selection(&s).expect("frame panel");
        let inputs = sections::editable_input_rects(
            rect,
            visible_for(&panel),
            &panel.snapshot.fills,
            &panel.snapshot.effects,
        )
        .into_iter()
        .filter(|(f, _)| *f == PropertyFocus::Padding)
        .count();
        (inputs, panel.snapshot.layout_padding.shorthand())
    };
    assert_eq!(padding("12"), (1, "12".to_string()));
    assert_eq!(padding("[10, 20]"), (1, "10 20".to_string()));
    assert_eq!(padding("[8, 24, 32, 24]"), (1, "8 24 32".to_string()));
    assert_eq!(padding("[8, 24, 32, 4]"), (1, "8 24 32 4".to_string()));
}

/// A frame laid out by `layout`, selected, with the panel's rects.
fn layout_panel(layout: &str) -> PropertyPanel {
    let mut state = state_from(&format!(
        r##"{{ "version": "1.0.0", "children": [
              {{"type":"frame","id":"f","name":"Frame",
               "x":40,"y":40,"width":360,"height":240,
               {layout},"children":[]}}
        ]}}"##
    ));
    state.set_single_selection(NodeId::new("f"));
    state.editor_ui.locale = de_editor_core::Locale::EnUs;
    PropertyPanel::for_selection(&state).expect("frame panel")
}

const RECT: Rect = Rect {
    origin: Point2D { x: 0.0, y: 0.0 },
    size: Point2D {
        x: 280.0,
        y: 1200.0,
    },
};

#[test]
fn the_alignment_grid_is_in_the_section_and_every_cell_is_hittable() {
    let panel = layout_panel(r#""layout":"horizontal","gap":0"#);
    let cells: Vec<_> = panel
        .popup_action_rects(RECT)
        .into_iter()
        .filter(|(a, _)| matches!(a, PropertyPanelAction::SetLayoutAlignment { .. }))
        .collect();
    assert_eq!(cells.len(), 9);
    for (action, r) in cells {
        let centre = Point2D::new(r.origin.x + r.size.x / 2.0, r.origin.y + r.size.y / 2.0);
        assert_eq!(panel.hit_test_action(RECT, centre), Some(action));
    }
    // Spread children have no place along the main axis: only the cross
    // alignment is left to pick.
    let spread = layout_panel(r#""layout":"horizontal","justifyContent":"space_between""#);
    let rects = spread.popup_action_rects(RECT);
    let count = |want: fn(&PropertyPanelAction) -> bool| {
        rects.iter().filter(|(action, _)| want(action)).count()
    };
    assert_eq!(
        count(|a| matches!(a, PropertyPanelAction::SetLayoutAlign(_))),
        9
    );
    assert_eq!(
        count(|a| matches!(a, PropertyPanelAction::SetLayoutAlignment { .. })),
        0
    );
    // A free layout arranges nothing.
    let free = layout_panel(r#""layout":"none""#);
    assert!(!free
        .popup_action_rects(RECT)
        .iter()
        .any(|(a, _)| matches!(a, PropertyPanelAction::SetLayoutAlignment { .. })));
}

#[test]
fn the_layout_menu_lists_what_applies_and_wins_over_the_sections_beneath() {
    use crate::widgets::property_panel_layout_menu::is_layout_align_popover_row;
    for (layout, rows) in [
        (r#""layout":"vertical","gap":8"#, 4),
        (r#""layout":"horizontal","gap":8"#, 5),
        (r#""layout":"grid","columns":2"#, 4),
        (r#""layout":"none""#, 1),
    ] {
        let mut panel = layout_panel(layout);
        let paints = |panel: &PropertyPanel| {
            let mut backend = CountingBackend::default();
            let mut cx = PaintCx {
                backend: &mut backend,
            };
            panel.paint(&mut cx, RECT);
            backend.texts.iter().any(|text| text == "Clip Content")
        };
        assert!(!paints(&panel), "{layout}: closed");
        panel.layout_align_popover_open = true;
        assert!(paints(&panel), "{layout}: open");
        let menu = panel.layout_menu_rect(RECT).expect("menu");
        let targets: Vec<_> = panel
            .popup_action_rects(RECT)
            .into_iter()
            .filter(|(a, _)| is_layout_align_popover_row(a))
            .collect();
        assert_eq!(targets.len(), rows, "{layout}");
        for (action, r) in targets {
            let centre = Point2D::new(r.origin.x + r.size.x / 2.0, r.origin.y + r.size.y / 2.0);
            assert!(menu.contains(centre));
            assert!(panel.layout_align_popover_contains(RECT, centre));
            assert_eq!(panel.hit_test_action(RECT, centre), Some(action));
        }
    }
}

#[test]
fn a_sizing_mode_is_picked_from_the_end_of_its_field() {
    use crate::widgets::property_panel_action::SizingMode;
    use crate::widgets::property_panel_interactions::InteractionMenuHit;
    use de_editor_core::interaction_edit::InteractionMenuTarget;
    use de_editor_core::PropertyFocus;
    let mut panel = layout_panel(r#""layout":"vertical""#);
    for width in [true, false] {
        let target = InteractionMenuTarget::Sizing { width };
        let tail = panel
            .popup_action_rects(RECT)
            .into_iter()
            .find(|(a, _)| *a == PropertyPanelAction::ToggleInteractionMenu(target))
            .map(|(_, r)| r)
            .expect("mode");
        // The number stays editable beside it.
        let focus = if width {
            PropertyFocus::SizeW
        } else {
            PropertyFocus::SizeH
        };
        let number = Point2D::new(tail.origin.x - 8.0, tail.origin.y + 10.0);
        assert_eq!(panel.hit_test(RECT, number), Some(focus));
        assert_eq!(panel.hit_test_action(RECT, number), None);

        panel.interaction_menu_open = true;
        panel.interaction_menu_target = target;
        let menu = crate::widgets::property_panel_interactions::interaction_menu_rect(
            panel.interaction_menu_anchor_rect(RECT).expect("anchor"),
            SizingMode::ALL.len(),
            crate::widgets::property_panel_interactions::interaction_menu_viewport(RECT),
        );
        assert!(menu.origin.x >= RECT.origin.x);
        assert!(menu.origin.x + menu.size.x <= RECT.origin.x + RECT.size.x);
        let picked: Vec<_> = (0..menu.size.y as usize)
            .filter_map(|y| {
                let at = Point2D::new(menu.origin.x + 20.0, menu.origin.y + y as f32);
                match panel.interaction_menu_hit(RECT, at) {
                    InteractionMenuHit::Row(action) => Some(action),
                    _ => None,
                }
            })
            .collect();
        for mode in SizingMode::ALL {
            assert!(picked.contains(&PropertyPanelAction::SetSizing { width, mode }));
        }
    }
}
