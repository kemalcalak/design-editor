//! Components tab — the category pills. Sibling of
//! `component_browser_panel.rs` for the 800-line cap.
//!
//! A pill is sized from its label's painted width: the panel's paint calls
//! [`ComponentBrowserPanel::measure_labels`] first, and every rect after it
//! (paint's, the hit-test's and the hover's) reads those widths back from
//! the shared `label_widths` cache.

use crate::widgets::button::paint_button_feedback_wash;
use crate::widgets::component_browser_kits::{CONFIRM_FONT, KIT_LABEL_FONT};
use crate::widgets::component_browser_panel::{ComponentBrowserPanel, HEADER_H, PAD};
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, RenderBackend};
use de_editor_core::{ComponentBrowserButton, ComponentCategory};

/// Height of the pill block while its pills fit one line.
const PILL_ROW_H: f32 = 36.0;
const PILL_H: f32 = 22.0;
pub(in crate::widgets) const PILL_PAD_X: f32 = 10.0;
const PILL_GAP: f32 = 6.0;
const PILL_FONT: f32 = 11.0;

/// The 6 categories actually shipped by the built-in starter kit
/// plus "All" — paint walks this in order and skips a category with
/// no matching components in the active kit set.
pub(in crate::widgets) const CATEGORIES: [(Option<ComponentCategory>, &str); 9] = [
    (None, "componentBrowser.category.all"),
    (
        Some(ComponentCategory::Buttons),
        "componentBrowser.category.buttons",
    ),
    (
        Some(ComponentCategory::Inputs),
        "componentBrowser.category.inputs",
    ),
    (
        Some(ComponentCategory::Cards),
        "componentBrowser.category.cards",
    ),
    (
        Some(ComponentCategory::Navigation),
        "componentBrowser.category.nav",
    ),
    (
        Some(ComponentCategory::Layout),
        "componentBrowser.category.layout",
    ),
    (
        Some(ComponentCategory::Feedback),
        "componentBrowser.category.feedback",
    ),
    (
        Some(ComponentCategory::DataDisplay),
        "componentBrowser.category.data",
    ),
    (
        Some(ComponentCategory::Other),
        "componentBrowser.category.other",
    ),
];

impl ComponentBrowserPanel<'_> {
    /// Measure every label a rect of this tab is sized from. All of them,
    /// shown or not: picking another kit changes which pills exist, and
    /// arming a delete swaps the trash button for the confirm buttons, so
    /// the hit-test right after such a change already reads real widths.
    pub(in crate::widgets) fn measure_labels(&self, backend: &mut dyn RenderBackend) {
        let mut widths = LabelWidths::measuring(backend);
        for (_, key) in CATEGORIES {
            widths.chrome(self.t(key), PILL_FONT);
        }
        widths.chrome(self.t("componentBrowser.kit"), KIT_LABEL_FONT);
        widths.chrome(self.t("common.delete"), CONFIRM_FONT);
        widths.chrome(self.t("common.cancel"), CONFIRM_FONT);
    }

    /// The pills' rects + their categories, in paint order, wrapped onto
    /// as many lines as the rail's width needs. They sit below the kit
    /// strip (panel order: header / kit selector / imported kits / pills /
    /// search / grid).
    pub(in crate::widgets) fn pill_rects(
        &self,
        panel: Rect,
    ) -> Vec<(Rect, Option<ComponentCategory>)> {
        let pills = self.visible_categories();
        let mut out = Vec::with_capacity(pills.len());
        let left = panel.origin.x + PAD;
        let right = panel.origin.x + panel.size.x - PAD;
        let mut widths = LabelWidths::cached();
        let mut x = left;
        let mut y = panel.origin.y + HEADER_H + self.strips_height() + (PILL_ROW_H - PILL_H) / 2.0;
        for &(cat, label_key) in pills {
            let label_w = widths.chrome(self.t(label_key), PILL_FONT);
            // A label wider than the rail is cut, never a pill past its edge.
            let w = (label_w + PILL_PAD_X * 2.0).min((right - left).max(0.0));
            if x > left && x + w > right {
                x = left;
                y += PILL_H + PILL_GAP;
            }
            out.push((
                Rect {
                    origin: Point2D::new(x, y),
                    size: Point2D::new(w, PILL_H),
                },
                cat,
            ));
            x += w + PILL_GAP;
        }
        out
    }

    /// Height of the pill block — one [`PILL_ROW_H`] line, plus a line
    /// per wrap.
    pub(in crate::widgets) fn pills_height(&self, panel: Rect) -> f32 {
        let lines = self.pill_rects(panel).last().map_or(1.0, |(last, _)| {
            let first_y =
                panel.origin.y + HEADER_H + self.strips_height() + (PILL_ROW_H - PILL_H) / 2.0;
            ((last.origin.y - first_y) / (PILL_H + PILL_GAP)).round() + 1.0
        });
        PILL_ROW_H + (lines - 1.0) * (PILL_H + PILL_GAP)
    }

    pub(in crate::widgets) fn paint_pills(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        for (pill, cat) in self.pill_rects(rect) {
            let active = cat == self.active_category;
            let (fill, fg) = if active {
                (self.theme.primary, self.theme.primary_foreground)
            } else {
                (self.theme.muted, self.theme.muted_foreground)
            };
            cx.backend.fill_round_rect(pill, PILL_H / 2.0, fill);
            let target = ComponentBrowserButton::Category(cat);
            paint_button_feedback_wash(
                cx.backend,
                &self.theme,
                pill,
                PILL_H / 2.0,
                self.hover == Some(target),
                self.is_pressed(target),
            );
            let label = LabelWidths::measuring(cx.backend).fit_chrome(
                self.label_for(cat),
                pill.size.x - PILL_PAD_X * 2.0,
                PILL_FONT,
            );
            self.text(
                cx,
                &label,
                pill.origin.x + PILL_PAD_X,
                pill.origin.y + PILL_H / 2.0 + 4.0,
                PILL_FONT,
                fg,
            );
        }
    }

    /// Translated label for a category — `None` = "All".
    pub(in crate::widgets) fn label_for(&self, cat: Option<ComponentCategory>) -> &'static str {
        let key = CATEGORIES
            .iter()
            .find_map(|(c, k)| if *c == cat { Some(*k) } else { None })
            .unwrap_or("componentBrowser.category.all");
        self.t(key)
    }
}
