//! The panel labels the last paint had to cut (#402). Resting the pointer
//! on one shows the whole text, so a language whose word does not fit a
//! narrow field still says what the field is.
//!
//! Whether a label is cut is only known once it was measured against its
//! value, so paint notes it here and hover reads the note back.

use std::cell::RefCell;
use std::rc::Rc;

use crate::widgets::{tooltip, PaintCx};
use crate::{Point2D, Rect, Theme};

thread_local! {
    static CUT: RefCell<Vec<(Rect, Rc<str>)>> = const { RefCell::new(Vec::new()) };
}

/// A paint of the panel starts: nothing is cut yet.
pub(crate) fn begin() {
    CUT.with_borrow_mut(Vec::clear);
}

/// `label` was painted cut; `area` is what the pointer rests on.
pub(crate) fn note(area: Rect, label: &str) {
    CUT.with_borrow_mut(|cut| cut.push((area, label.into())));
}

/// The cut label under `point`, by its place in the last paint.
pub(crate) fn at(point: Point2D) -> Option<usize> {
    CUT.with_borrow(|cut| cut.iter().position(|(area, _)| area.contains(point)))
}

/// The whole text of every label the last paint cut.
pub fn last_paint() -> Vec<String> {
    CUT.with_borrow(|cut| cut.iter().map(|(_, label)| label.to_string()).collect())
}

/// Paint the whole text of cut label `index` inside `panel`'s width.
pub(crate) fn paint_tooltip(cx: &mut PaintCx<'_>, theme: &Theme, panel: Rect, index: usize) {
    let Some((area, label)) = CUT.with_borrow(|cut| cut.get(index).cloned()) else {
        return;
    };
    let size = tooltip::TOOLTIP_FONT_SIZE;
    let width = crate::widgets::property_panel_field::width(cx, &label, size, 400)
        + tooltip::TOOLTIP_PAD_X * 2.0;
    let last_x = panel.origin.x + panel.size.x - width - 4.0;
    let left = area.origin.x.min(last_x).max(panel.origin.x + 4.0);
    let anchor = Rect::xywh(left, area.origin.y, width, area.size.y);
    crate::widgets::property_panel_corner::paint_tooltip(cx, theme, anchor, &label);
}
