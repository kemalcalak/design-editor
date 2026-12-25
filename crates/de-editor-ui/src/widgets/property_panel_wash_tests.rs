//! Tests for `property_panel::action_wash_rect`: the hover wash of the
//! alignment segments hugs their centred icon instead of filling the cell,
//! which stays the hit target.

use super::property_panel::{action_wash_rect, PropertyPanelAction, TextAlignValue};
use crate::{Point2D, Rect};

#[test]
fn action_wash_centers_on_align_icon() {
    let cell = Rect {
        origin: Point2D::new(40.0, 80.0),
        size: Point2D::new(64.0, 28.0),
    };
    let wash = action_wash_rect(
        &PropertyPanelAction::SetTextAlign(TextAlignValue::Center),
        cell,
    );
    // ~16px icon + 2 × 6px padding = 28px, centred in the 64px cell.
    assert!(
        (wash.size.x - 28.0).abs() < 0.5,
        "align wash should hug the icon (~28px), got {}",
        wash.size.x
    );
    let cell_center = cell.origin.x + cell.size.x / 2.0;
    let wash_center = wash.origin.x + wash.size.x / 2.0;
    assert!(
        (wash_center - cell_center).abs() < 0.5,
        "align wash should be centred on the cell"
    );
}

#[test]
fn action_wash_passthrough_for_non_fit_actions() {
    let cell = Rect {
        origin: Point2D::new(10.0, 10.0),
        size: Point2D::new(200.0, 30.0),
    };
    let wash = action_wash_rect(&PropertyPanelAction::CreateComponent, cell);
    assert_eq!(
        wash, cell,
        "other actions should keep their full walker rect"
    );
}
