//! The panel's slot rows and their writes (#376).

use super::tests_slots::state;
use super::{slot_field, PanelProperties};
use crate::{EditorState, NodeId};

fn select(state: &mut EditorState, id: &str) {
    state.set_single_selection(NodeId::new(id));
}

#[test]
fn an_instance_lists_its_slots_apart_from_its_values() {
    let mut state = state();
    select(&mut state, "c1");
    let PanelProperties::Instance(rows) = state.panel_properties() else {
        panic!("rows");
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "title");
    let slots = state.panel_slots();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0].name, "actions");
    assert!(!slots[0].filled && slots[0].has_preferred);
    assert_eq!(slots[0].content, ["Button"]);
    assert_eq!(slots[0].offers, 1);
    assert_eq!(state.slot_choices(0), [("btn".into(), "Button".into())]);
    // No list: every component but the ones that show a card.
    let choices = state.slot_choices(1);
    let ids: Vec<&str> = choices.iter().map(|c| c.0.as_str()).collect();
    assert!(ids.contains(&"btn") && ids.contains(&"chip"));
    assert!(!ids.contains(&"card") && !ids.contains(&"panel"));
}

#[test]
fn adding_and_resetting_are_one_undo_step_each() {
    let mut state = state();
    select(&mut state, "c1");
    let before = state.doc.clone();
    assert!(state.add_to_selected_slot(0, 0));
    assert!(state.add_to_selected_slot(0, 0));
    let row = state.panel_slots()[0].clone();
    assert!(row.filled);
    assert_eq!(row.content, ["Button", "Button"]);
    assert_eq!(state.selection.anchor.as_str(), "c1");
    // Ids stay unique however often a slot is filled.
    for instance in ["c1", "c2", "p"] {
        select(&mut state, instance);
        for _ in 0..5 {
            assert!(state.add_to_selected_slot(0, 0));
        }
    }
    assert!(crate::duplicate_ids::find_duplicate_ids(&state.doc).is_empty());
    for _ in 0..15 {
        state.undo();
    }
    select(&mut state, "c1");
    assert!(state.reset_selected_slot(0));
    assert_eq!(state.doc, before);
    // Nothing to reset, no such choice.
    assert!(!state.reset_selected_slot(0));
    assert!(!state.add_to_selected_slot(0, 9));
    state.undo();
    assert_eq!(state.panel_slots()[0].content.len(), 2);
}

#[test]
fn a_frame_inside_a_master_offers_a_slot() {
    let mut state = state();
    state.ui.active_page_index = 1;
    state.remove_component_slots_for_test();
    select(&mut state, "card-actions");
    let PanelProperties::Bindable(fields) = state.panel_properties() else {
        panic!("offers");
    };
    assert_eq!(fields[0], slot_field());
    assert!(state.bind_selected_to_new_property(slot_field()));
    let slot = state.props_context().slot("card", "frame").unwrap();
    assert_eq!(slot.key, "card-actions");
    assert_eq!(slot.preferred, ["btn"]);
}

impl EditorState {
    fn remove_component_slots_for_test(&mut self) {
        if let Some(jian_ops_schema::node::PenNode::Frame(card)) =
            super::edit::find_node_mut(&mut self.doc, "card")
        {
            card.component_properties = None;
        }
    }
}
