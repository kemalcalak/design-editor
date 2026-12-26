//! The regrouped property panel (#402) driven like a person does: real
//! presses, hovers, keys and wheel steps through the host, in both
//! densities, with the document checked after each.

use super::WidgetHostNative;
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::{NodeId, PropertyFocus};
use de_editor_ui::widgets::property_panel_action::SizingMode;
use de_editor_ui::widgets::{PropertyPanel, PropertyPanelAction as A};
use de_editor_ui::{Point2D, Rect};
use serde_json::{json, Value};

pub(super) const W: f32 = 1200.0;
pub(super) const H: f32 = 1600.0;

const DOC: &str = r##"{
  "version":"1.0.0",
  "variables":{"ink":{"type":"color","value":"#112233"}},
  "children":[
    {"type":"frame","id":"btn","name":"Button","reusable":true,"x":0,"y":600,"width":80,"height":30},
    {"type":"frame","id":"card","name":"Card","reusable":true,"x":0,"y":700,"width":200,"height":160,
     "componentProperties":{
       "badge":{"type":"boolean","default":true,"bind":[{"node":"card-badge","field":"visible"}]},
       "title":{"type":"text","default":"Plan","bind":[{"node":"card-title","field":"content"}]},
       "actions":{"type":"slot","bind":[{"node":"card-actions","field":"children"}]}},
     "children":[
       {"type":"rectangle","id":"card-badge","width":10,"height":10},
       {"type":"text","id":"card-title","content":"Plan"},
       {"type":"frame","id":"card-actions","slot":["btn"],"children":[]}]},
    {"type":"ref","id":"inst","ref":"card","x":300,"y":700},
    {"type":"frame","id":"screen","x":0,"y":0,"width":400,"height":500,"layout":"vertical","gap":8,
     "children":[
       {"type":"frame","id":"row","name":"Row","width":120,"height":40,"layout":"horizontal","gap":4,
        "fill":[{"type":"solid","color":"#ABCDEF"}],
        "children":[{"type":"rectangle","id":"dot","width":20,"height":20}]},
       {"type":"rectangle","id":"tall","width":60,"height":90}]}
  ]
}"##;

pub(super) fn host(density: ChromeDensity, selected: &str) -> WidgetHostNative {
    let mut host = WidgetHostNative::new();
    let doc = jian_ops_schema::load_str(DOC)
        .expect("fixture parses")
        .value;
    *host.editor_state_mut() = de_editor_core::EditorState::from_document(doc);
    let state = host.editor_state_mut();
    state.editor_ui.set_chrome_density(density);
    state.set_single_selection(NodeId::new(selected));
    host.last_viewport_w = W;
    host.last_viewport_h = H;
    host.mark_paint_dirty_for_test();
    host
}

pub(super) fn both(selected: &str, check: impl Fn(&mut WidgetHostNative)) {
    for density in [ChromeDensity::Compact, ChromeDensity::Comfortable] {
        check(&mut host(density, selected));
    }
}

pub(super) fn node(host: &WidgetHostNative, id: &str) -> Value {
    let node =
        de_editor_core::walkers::find_node(host.editor_state().active_children(), &NodeId::new(id))
            .expect("node");
    serde_json::to_value(node).expect("serializes")
}

pub(super) fn panel(host: &WidgetHostNative) -> (PropertyPanel, Rect) {
    (
        PropertyPanel::for_selection(host.editor_state()).expect("panel"),
        host.property_rect(W, H),
    )
}

pub(super) fn click(host: &mut WidgetHostNative, at: Point2D) {
    assert!(host.apply_press(at.x, at.y, W, H));
    host.apply_release_with_viewport(W, H);
}

/// Where a press reaches the button for `want`.
pub(super) fn at(host: &WidgetHostNative, want: &A) -> Point2D {
    find(host, |panel, rect, p| {
        panel.hit_test_action(rect, p).as_ref() == Some(want)
    })
    .unwrap_or_else(|| panic!("no button for {want:?}"))
}

pub(super) fn offers(host: &WidgetHostNative, want: impl Fn(&A) -> bool) -> bool {
    find(host, |panel, rect, p| {
        panel.hit_test_action(rect, p).as_ref().is_some_and(&want)
    })
    .is_some()
}

pub(super) fn press(host: &mut WidgetHostNative, want: A) {
    let point = at(host, &want);
    click(host, point);
}

/// The first point of the panel that `found` accepts, a little inside it.
pub(super) fn find(
    host: &WidgetHostNative,
    found: impl Fn(&PropertyPanel, Rect, Point2D) -> bool,
) -> Option<Point2D> {
    let (panel, rect) = panel(host);
    let mut y = rect.origin.y + 1.0;
    while y < rect.origin.y + rect.size.y {
        let mut x = rect.origin.x + 1.0;
        while x < rect.origin.x + rect.size.x {
            let point = Point2D::new(x, y);
            if found(&panel, rect, point) {
                return Some(point);
            }
            x += 5.0;
        }
        y += 4.0;
    }
    None
}

pub(super) fn scan(
    host: &WidgetHostNative,
    found: impl Fn(&PropertyPanel, Rect, Point2D) -> bool,
) -> Point2D {
    find(host, found).expect("a point for it")
}

pub(super) fn type_into(host: &mut WidgetHostNative, focus: PropertyFocus, text: &str) {
    let point = scan(host, |panel, rect, p| {
        panel.hit_test(rect, p) == Some(focus) && panel.hit_test_action(rect, p).is_none()
    });
    click(host, point);
    assert_eq!(host.editor_state().ui.property_focus, Some(focus));
    assert!(host.apply_select_all());
    for c in text.chars() {
        assert!(host.apply_text(c));
    }
    assert!(host.apply_send());
}

pub(super) fn undos(host: &WidgetHostNative) -> usize {
    host.editor_state().history.past.len()
}

/// Open the sizing list of one side and press the row for `mode`.
pub(super) fn pick_sizing(host: &mut WidgetHostNative, width: bool, mode: SizingMode) {
    use de_editor_core::interaction_edit::InteractionMenuTarget;
    use de_editor_ui::widgets::property_panel_interactions::InteractionMenuHit;
    press(
        host,
        A::ToggleInteractionMenu(InteractionMenuTarget::Sizing { width }),
    );
    let row = scan(host, |panel, rect, p| {
        matches!(panel.interaction_menu_hit(rect, p),
            InteractionMenuHit::Row(A::SetSizing { mode: m, .. }) if m == mode)
    });
    host.apply_cursor_move(row.x, row.y);
    click(host, row);
    assert!(!host.editor_state().editor_ui.interaction_menu_open);
}

#[test]
fn a_sizing_mode_is_one_undo_step_and_repeating_it_none() {
    both("row", |host| {
        let before = undos(host);
        pick_sizing(host, true, SizingMode::Fill);
        assert_eq!(node(host, "row")["width"], json!("fill_container"));
        assert_eq!(undos(host), before + 1);
        pick_sizing(host, true, SizingMode::Fill);
        assert_eq!(undos(host), before + 1, "the mode it has already");
        pick_sizing(host, false, SizingMode::Hug);
        assert_eq!(node(host, "row")["height"], json!("fit_content"));
        // Fixed keeps the size it had on screen.
        pick_sizing(host, true, SizingMode::Fixed);
        assert_eq!(node(host, "row")["width"], json!(400.0));
        for _ in 0..3 {
            assert!(host.apply_undo());
        }
        assert_eq!(node(host, "row")["width"], json!(120.0));
        assert_eq!(node(host, "row")["height"], json!(40.0));
    });
}

#[test]
fn numbers_beside_a_sizing_mode_and_a_grid_are_typed() {
    both("row", |host| {
        type_into(host, PropertyFocus::SizeW, "150");
        type_into(host, PropertyFocus::LayoutGap, "12");
        type_into(host, PropertyFocus::Padding, "10 16");
        type_into(host, PropertyFocus::Opacity, "50");
        type_into(host, PropertyFocus::PositionR, "6");
        let row = node(host, "row");
        assert_eq!(row["width"], json!(150.0));
        assert_eq!(row["gap"], json!(12.0));
        assert_eq!(row["padding"], json!([10.0, 16.0, 10.0, 16.0]));
        assert_eq!(row["opacity"], json!(0.5));
        assert_eq!(row["cornerRadius"], json!(6.0));
    });
}

#[test]
fn the_alignment_grid_and_the_layout_menu_write_the_layout() {
    use de_editor_ui::widgets::property_panel_action::{LayoutAlignValue, LayoutJustifyValue};
    both("row", |host| {
        press(
            host,
            A::SetLayoutAlignment {
                justify: LayoutJustifyValue::Center,
                align: LayoutAlignValue::End,
            },
        );
        let row = node(host, "row");
        assert_eq!(row["justifyContent"], json!("center"));
        assert_eq!(row["alignItems"], json!("end"));

        press(host, A::ToggleLayoutAlignPopover);
        press(host, A::SetLayoutJustify(LayoutJustifyValue::SpaceBetween));
        assert_eq!(node(host, "row")["justifyContent"], json!("space_between"));
        if !host.editor_state().editor_ui.layout_align_popover_open {
            press(host, A::ToggleLayoutAlignPopover);
        }
        press(host, A::ToggleLayoutWrap);
        assert_eq!(node(host, "row")["wrap"], json!(true));
        host.apply_escape();
        assert!(!host.editor_state().editor_ui.layout_align_popover_open);
        type_into(host, PropertyFocus::LayoutRowGap, "9");
        assert_eq!(node(host, "row")["rowGap"], json!(9.0));
    });
}

#[test]
fn lock_stroke_and_the_collapsed_sections_open_from_their_titles() {
    both("row", |host| {
        press(host, A::ToggleNodeLock);
        assert_eq!(node(host, "row")["locked"], json!(true));
        press(host, A::ToggleNodeLock);
        assert_ne!(node(host, "row")["locked"], json!(true));
        // Each press is an undo step of its own.
        assert_eq!(undos(host), 2);
        assert!(host.apply_undo());
        assert_eq!(node(host, "row")["locked"], json!(true));
        assert!(host.apply_undo());
        assert_ne!(node(host, "row")["locked"], json!(true));

        assert!(!offers(host, |a| *a == A::RemoveStroke));
        press(host, A::AddStroke);
        assert!(node(host, "row")["stroke"].is_object());
        press(host, A::RemoveStroke);
        assert!(node(host, "row").get("stroke").is_none());
        assert!(host.apply_undo());
        assert!(node(host, "row")["stroke"].is_object());

        press(host, A::ToggleAppearanceMore);
        assert!(
            host.editor_state()
                .editor_ui
                .inspector_sections
                .appearance_more
        );
        press(host, A::ToggleCodeSection);
        assert!(host.editor_state().editor_ui.inspector_sections.code);
        press(host, A::ToggleCodeSection);
        assert!(!host.editor_state().editor_ui.inspector_sections.code);
    });
}

#[test]
fn a_fill_is_bound_shown_by_name_and_removed() {
    use de_editor_core::ColorTarget;
    both("row", |host| {
        let braces = A::ToggleColorVariablePicker(ColorTarget::Fill);
        press(host, braces.clone());
        let (panel, rect) = panel(host);
        let layout = panel
            .color_variable_picker_layout(rect)
            .expect("the variable list");
        let row = layout.rows[0].1;
        click(
            host,
            Point2D::new(row.origin.x + 20.0, row.origin.y + row.size.y / 2.0),
        );
        assert_eq!(node(host, "row")["fill"][0]["color"], json!("$ink"));
        // The name is now the way back into the list.
        press(host, braces);
        assert!(host
            .editor_state()
            .editor_ui
            .property_color_variable_picker_open
            .is_some());
        host.apply_escape();
        press(host, A::RemoveFill(0));
        assert!(node(host, "row")
            .get("fill")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty));
    });
}

#[test]
fn an_instance_is_driven_from_its_own_sections() {
    use de_editor_ui::widgets::property_panel_slots::SlotAction;
    both("inst", |host| {
        let toggle = scan(host, |panel, rect, p| {
            matches!(
                panel.hit_test_action(rect, p),
                Some(A::ToggleInstanceProp(_))
            )
        });
        click(host, toggle);
        assert_eq!(node(host, "inst")["props"]["badge"], json!(false));

        press(host, A::Slot(SlotAction::Add { slot: 0, choice: 0 }));
        assert!(node(host, "inst").to_string().contains("btn"));
        press(host, A::Slot(SlotAction::Reset { slot: 0 }));
        assert!(!node(host, "inst").to_string().contains("btn"));

        press(host, A::GoToComponent);
        assert_eq!(host.editor_state().selection.anchor.as_str(), "card");
        host.editor_state_mut()
            .set_single_selection(NodeId::new("inst"));
        press(host, A::DetachInstance);
        assert_ne!(node(host, "inst")["type"], json!("ref"));
    });
}

#[test]
fn a_mixed_selection_keeps_its_values_and_offers_no_single_node_control() {
    both("dot", |host| {
        host.editor_state_mut()
            .apply(de_editor_core::EditorCommand::SetSelectionSet {
                node_ids: vec![NodeId::new("dot"), NodeId::new("tall")],
            });
        let (before_dot, before_tall) = (node(host, "dot"), node(host, "tall"));
        assert!(!offers(host, |a| *a == A::ToggleNodeLock));
        assert!(!offers(host, |a| *a == A::ToggleAppearanceMore));
        assert!(!offers(host, |action| matches!(
            action,
            A::ToggleInteractionMenu(
                de_editor_core::interaction_edit::InteractionMenuTarget::Sizing { .. }
            )
        )));
        let rect = host.property_rect(W, H);
        // Clicking through the panel writes nothing.
        for y in 0..12 {
            let y = rect.origin.y + 60.0 + y as f32 * 9.0;
            host.apply_press(rect.origin.x + 40.0, y, W, H);
            host.apply_release_with_viewport(W, H);
        }
        assert_eq!(node(host, "dot"), before_dot);
        assert_eq!(node(host, "tall"), before_tall);
    });
}

#[test]
fn hovering_an_icon_button_marks_it_for_its_label() {
    both("row", |host| {
        for want in [A::ToggleNodeLock, A::ToggleAppearanceMore] {
            let point = at(host, &want);
            host.apply_cursor_move(point.x, point.y);
            let index = host.editor_state().editor_ui.property_action_hover;
            let (panel, rect) = panel(host);
            assert_eq!(index, panel.action_hover_index(rect, point), "{want:?}");
            assert!(index.is_some(), "{want:?}");
        }
    });
}

#[test]
fn a_scrolled_panel_is_pressed_where_it_is_painted() {
    const SHORT: f32 = 420.0;
    both("row", |host| {
        let rect = host.property_rect(W, SHORT);
        let (x, y) = (rect.origin.x + 40.0, rect.origin.y + 120.0);
        host.last_viewport_h = SHORT;
        for _ in 0..40 {
            host.apply_wheel(x, y, -60.0, W, SHORT);
        }
        let panel = PropertyPanel::for_selection(host.editor_state()).expect("panel");
        // Code is the last row, far below a window this short.
        let point = (0..rect.size.y as usize)
            .map(|dy| Point2D::new(x, rect.origin.y + dy as f32))
            .find(|p| panel.hit_test_action(rect, *p) == Some(A::ToggleCodeSection))
            .expect("Code is scrolled into view");
        assert!(host.editor_state().editor_ui.property_panel_scroll.offset > 0.0);
        assert!(host.apply_press(point.x, point.y, W, SHORT));
        host.apply_release_with_viewport(W, SHORT);
        assert!(host.editor_state().editor_ui.inspector_sections.code);
    });
}
