//! Slot rows in the property panel (#376): what an instance shows, the add
//! list, reset, the offer on a frame inside a master, and the labels in
//! several languages.

use super::property_panel::{PropertyPanel, PropertyPanelAction};
use super::property_panel_component_props::BindOffer;
use super::property_panel_slots::{self as slots, SlotAction};
use super::property_panel_test_support::{state_from, CountingBackend};
use crate::widgets::property_panel_dispatch::apply_instance_lifecycle_action;
use crate::widgets::property_panel_dispatch_interactions::apply_interaction_action;
use crate::widgets::{PaintCx, Widget};
use crate::{Point2D, Rect};
use de_editor_core::interaction_edit::InteractionMenuTarget;
use de_editor_core::{EditorState, NodeId};
use de_i18n::Locale;

/// A card with an `actions` slot (two preferred components), a `body` slot
/// (none named) and an instance of it.
const DOC: &str = r##"{
  "version":"1.0.0",
  "children":[
    {"type":"frame","id":"btn","name":"Button","reusable":true,"width":80,"height":30},
    {"type":"frame","id":"link","name":"Link","reusable":true,"width":60,"height":20},
    {"type":"frame","id":"card","name":"Card","reusable":true,"width":200,"height":160,
     "componentProperties":{
       "actions":{"type":"slot","bind":[{"node":"card-actions","field":"children"}]},
       "body":{"type":"slot","bind":[{"node":"card-body","field":"children"}]}},
     "children":[
       {"type":"frame","id":"card-actions","name":"Actions","slot":["btn","link"],
        "children":[{"type":"ref","id":"ok","ref":"btn"}]},
       {"type":"frame","id":"card-body","name":"Body"}]},
    {"type":"ref","id":"c1","ref":"card","x":300,"y":0}
  ]
}"##;

const PANEL: Rect = Rect {
    origin: Point2D { x: 0.0, y: 0.0 },
    size: Point2D {
        x: 280.0,
        y: 1400.0,
    },
};

fn selected(id: &str) -> EditorState {
    let mut state = state_from(DOC);
    state.set_single_selection(NodeId::new(id));
    state
}

fn panel_for(state: &EditorState) -> PropertyPanel {
    PropertyPanel::for_selection(state).expect("panel builds")
}

fn center(rect: Rect) -> Point2D {
    Point2D::new(
        rect.origin.x + rect.size.x / 2.0,
        rect.origin.y + rect.size.y / 2.0,
    )
}

fn texts(state: &EditorState) -> Vec<String> {
    let mut backend = CountingBackend::default();
    panel_for(state).paint(
        &mut PaintCx {
            backend: &mut backend,
        },
        PANEL,
    );
    backend.texts
}

/// The rows of the open add list.
fn open_rows(state: &EditorState) -> Vec<(PropertyPanelAction, String)> {
    let InteractionMenuTarget::SlotContent { slot, page } = state.editor_ui.interaction_menu_target
    else {
        panic!("no slot list");
    };
    let panel = panel_for(state);
    slots::choice_menu_rows(&panel.labels, &panel.slot_choices, slot, page)
}

/// The slot rows' click targets, each checked against the panel's own hit
/// test.
fn actions(panel: &PropertyPanel) -> Vec<PropertyPanelAction> {
    let visible = panel.visible_sections();
    let top = super::property_panel_component_sections::rows_top(panel.section_tops(PANEL).slots);
    slots::action_rects(visible.slot_rows, 0.0, top, PANEL.size.x)
        .into_iter()
        .map(|(action, rect)| {
            assert_eq!(
                panel.hit_test_action(PANEL, center(rect)),
                Some(action.clone())
            );
            action
        })
        .collect()
}

fn list(slot: usize) -> PropertyPanelAction {
    PropertyPanelAction::ToggleInteractionMenu(InteractionMenuTarget::SlotContent { slot, page: 0 })
}

#[test]
fn each_slot_adds_from_its_list_and_resets() {
    let mut state = selected("c1");
    let panel = panel_for(&state);
    assert_eq!(actions(&panel), [list(0), list(1)]);
    let shown = texts(&state);
    for expected in ["actions", "body", "Default content", "Slots"] {
        assert!(shown.iter().any(|t| t == expected), "{expected}: {shown:?}");
    }

    // The list names the preferred components, and picking one adds it.
    state.editor_ui.interaction_menu_open = true;
    state.editor_ui.interaction_menu_target =
        InteractionMenuTarget::SlotContent { slot: 0, page: 0 };
    let rows = open_rows(&state);
    let names: Vec<&str> = rows.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(names, ["Button", "Link"]);
    apply_instance_lifecycle_action(&mut state, &rows[1].0);
    assert!(!state.editor_ui.interaction_menu_open);

    let panel = panel_for(&state);
    assert_eq!(panel.slots[0].content, ["Link"]);
    let reset = PropertyPanelAction::Slot(SlotAction::Reset { slot: 0 });
    assert_eq!(actions(&panel), [list(0), reset.clone(), list(1)]);
    let shown = texts(&state);
    assert!(shown.iter().any(|t| t == "Link"), "{shown:?}");

    apply_instance_lifecycle_action(&mut state, &reset);
    assert!(!panel_for(&state).slots[0].filled);
    // One undo step each.
    state.undo();
    assert!(panel_for(&state).slots[0].filled);
    state.undo();
    assert!(!panel_for(&state).slots[0].filled);
}

#[test]
fn one_choice_adds_without_a_list() {
    let mut state = state_from(&DOC.replace(r#"["btn","link"]"#, r#"["btn"]"#));
    state.set_single_selection(NodeId::new("c1"));
    let add = PropertyPanelAction::Slot(SlotAction::Add { slot: 0, choice: 0 });
    assert_eq!(actions(&panel_for(&state))[0], add);
    apply_instance_lifecycle_action(&mut state, &add);
    apply_instance_lifecycle_action(&mut state, &add);
    assert_eq!(panel_for(&state).slots[0].content, ["Button", "Button"]);
}

#[test]
fn the_rows_push_the_sections_below_them() {
    let state = selected("c1");
    let mut visible = panel_for(&state).visible_sections();
    use super::property_panel_component_sections::slots_height;
    assert!(slots_height(&visible) > visible.slot_rows.height());
    visible.slot_rows = slots::SlotRowsLayout::EMPTY;
    assert_eq!(slots_height(&visible), 0.0);
    assert!(panel_for(&selected("btn")).slots.is_empty());
}

#[test]
fn a_frame_inside_a_master_offers_a_slot_property() {
    let doc = DOC.replace(
        r#""body":{"type":"slot","bind":[{"node":"card-body","field":"children"}]}"#,
        r#""tone":{"type":"text"}"#,
    );
    let mut state = state_from(&doc);
    state.set_single_selection(NodeId::new("card-body"));
    let shown = texts(&state);
    assert!(shown.iter().any(|t| t == "Slot property"), "{shown:?}");
    let bind = PropertyPanelAction::BindComponentProperty(BindOffer::Slot);
    apply_instance_lifecycle_action(&mut state, &bind);
    state.set_single_selection(NodeId::new("c1"));
    assert_eq!(panel_for(&state).slots.len(), 2);
}

#[test]
fn the_labels_follow_the_language() {
    for (locale, add, reset) in [
        (
            Locale::De,
            "Vorzugskomponente einfügen",
            "Auf Standard zurücksetzen",
        ),
        (Locale::Ja, "推奨コンポーネントを追加", "デフォルトに戻す"),
        (
            Locale::Tr,
            "Tercih edilen bileşeni ekle",
            "Varsayılana sıfırla",
        ),
    ] {
        let mut state = state_from(&DOC.replace(r#"["btn","link"]"#, r#"["btn"]"#));
        state.set_single_selection(NodeId::new("c1"));
        state.editor_ui.locale = locale;
        let action = PropertyPanelAction::Slot(SlotAction::Add { slot: 0, choice: 0 });
        apply_instance_lifecycle_action(&mut state, &action);
        // The buttons are icons: their labels show under the pointer.
        for (expected, button) in [
            (add, action),
            (
                reset,
                PropertyPanelAction::Slot(SlotAction::Reset { slot: 0 }),
            ),
        ] {
            let mut panel = panel_for(&state);
            let (_, rect) = panel
                .popup_action_rects(PANEL)
                .into_iter()
                .find(|(action, _)| *action == button)
                .unwrap_or_else(|| panic!("{locale:?} {button:?}"));
            panel.action_hover = panel.action_hover_index(PANEL, center(rect));
            let mut backend = CountingBackend::default();
            let mut cx = PaintCx {
                backend: &mut backend,
            };
            panel.paint(&mut cx, PANEL);
            let shown = backend.texts;
            assert!(
                shown.iter().any(|t| t == expected),
                "{locale:?} {expected}: {shown:?}"
            );
        }
    }
}

#[test]
fn every_choice_of_a_long_list_can_be_reached() {
    let mut doc: serde_json::Value = serde_json::from_str(DOC).unwrap();
    let children = doc["children"].as_array_mut().unwrap();
    for n in 0..45 {
        children.push(serde_json::json!({"type":"frame","id":format!("k{n}"),
            "name":format!("Part {n:02}"),"reusable":true,"width":10,"height":10}));
    }
    let mut state = state_from(&doc.to_string());
    state.set_single_selection(NodeId::new("c1"));
    // `body` names no preferred components: all but the card itself. The
    // last row turns the page, back to the first one at the end.
    let mut turn = list(1);
    let mut seen = Vec::new();
    for page in 0..5 {
        apply_interaction_action(&mut state, &turn);
        assert!(panel_for(&state)
            .interaction_menu_anchor_rect(PANEL)
            .is_some());
        let mut rows = open_rows(&state);
        assert!(rows.len() <= slots::MAX_CHOICES, "page {page}");
        let (next, label) = rows.pop().unwrap();
        assert_eq!(
            label,
            [
                "↓ 12–22 / 47",
                "↓ 23–33 / 47",
                "↓ 34–44 / 47",
                "↓ 45–47 / 47",
                "↑ 1–11 / 47"
            ][page]
        );
        turn = next;
        for (action, name) in rows {
            let choice = seen.len();
            let add = PropertyPanelAction::Slot(SlotAction::Add { slot: 1, choice });
            assert_eq!(action, add);
            seen.push(name);
        }
    }
    assert_eq!(turn, list(1));
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 47);
    // A row past the first page adds what it names.
    apply_instance_lifecycle_action(
        &mut state,
        &PropertyPanelAction::Slot(SlotAction::Add {
            slot: 1,
            choice: 46,
        }),
    );
    assert_eq!(panel_for(&state).slots[1].content, ["Part 44"]);
}

#[test]
fn choices_are_looked_up_only_while_their_list_is_open() {
    let mut state = selected("c1");
    assert!(panel_for(&state).slot_choices.is_empty());
    apply_interaction_action(&mut state, &list(0));
    assert_eq!(panel_for(&state).slot_choices.len(), 2);
    apply_interaction_action(&mut state, &list(0));
    assert!(panel_for(&state).slot_choices.is_empty());
}
