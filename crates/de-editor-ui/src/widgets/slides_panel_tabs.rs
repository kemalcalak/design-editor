//! The left rail's tab row (#30) — the header that switches the rail
//! between the Agent conversation, the Layers tree, the component
//! browser, the document's images and (for a deck) the slides navigator.
//!
//! Split out of `slides_panel.rs` at the 800-line ceiling.
//! `SlidesPanelTabs` is re-exported from the parent, so every import
//! path is unchanged.
//!
//! The tab on show is a soft pill with its glyph and label, every other
//! tab is its glyph alone (named by a hover tooltip), and the panel's close
//! button ends the row (`panel_toggle`). Where the row is tight the label
//! gives way: every tab stays reachable at the panel's narrowest. Which tabs EXIST is the flow's decision ([`SlidesTabRow`]):
//! the Chat tab needs an editor-owned conversation, the slides tab needs
//! boards; Layers, Components and Images are always there.

use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::{LeftPanelTab, SlidesPanelTarget};

use super::contains;
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::text_metrics::CHROME_FONT_FAMILY;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect, TextLayout, Theme};

/// Weight of the active tab's label.
const TAB_WEIGHT: u16 = 700;
/// Around the active tab's glyph and label.
const ACTIVE_PAD_X: f32 = 10.0;
const ICON_LABEL_GAP: f32 = 6.0;
/// The glyph of a tab that has no label is a little larger.
const ICON_ONLY_EXTRA: f32 = 1.0;
/// Below this a cut label says nothing; the pill keeps its glyph.
const MIN_LABEL_W: f32 = 24.0;

/// Most tabs the row can show.
const MAX_TABS: usize = 5;

/// The row's labels plus which of the optional tabs exist.
///
/// Resolved once by the flow for a document, then fed to layout AND
/// paint, so the rects the hit-test uses can never be laid out from a
/// different tab set than the one painted.
pub struct SlidesTabRow<'a> {
    pub chat_label: &'a str,
    pub layers_label: &'a str,
    pub components_label: &'a str,
    pub images_label: &'a str,
    pub slides_label: &'a str,
    /// Whether the Chat tab is offered.
    pub chat_available: bool,
    /// The slides tab needs boards to list — see the flow's
    /// `slides_tab_available`.
    pub slides_available: bool,
    pub density: ChromeDensity,
}

impl SlidesTabRow<'_> {
    /// The tabs on show, in row order: Agent · Layers · Components ·
    /// Images · Slides.
    fn tabs(&self) -> Vec<LeftPanelTab> {
        let mut tabs = Vec::with_capacity(MAX_TABS);
        if self.chat_available {
            tabs.push(LeftPanelTab::Chat);
        }
        tabs.extend([
            LeftPanelTab::Layers,
            LeftPanelTab::Components,
            LeftPanelTab::Images,
        ]);
        if self.slides_available {
            tabs.push(LeftPanelTab::Slides);
        }
        tabs
    }

    pub fn label(&self, tab: LeftPanelTab) -> &str {
        match tab {
            LeftPanelTab::Chat => self.chat_label,
            LeftPanelTab::Layers => self.layers_label,
            LeftPanelTab::Components => self.components_label,
            LeftPanelTab::Images => self.images_label,
            LeftPanelTab::Slides => self.slides_label,
        }
    }
}

/// The glyph a tab paints.
fn tab_icon(tab: LeftPanelTab) -> Icon {
    match tab {
        LeftPanelTab::Chat => Icon::MessageCircle,
        LeftPanelTab::Layers => Icon::LayersStack,
        LeftPanelTab::Components => Icon::Component,
        LeftPanelTab::Images => Icon::Image,
        LeftPanelTab::Slides => Icon::PresentationScreen,
    }
}

/// Rects of the tab row that heads the rail.
///
/// Resolved on its own (not only as part of the full slides layout)
/// because the row also paints — and takes clicks — while another tab
/// owns the rest of the rail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlidesPanelTabs {
    pub row: Rect,
    /// The tabs on show with their rects, in row order; unused slots are
    /// `None`.
    rects: [Option<(LeftPanelTab, Rect)>; MAX_TABS],
    /// The tab on show — the one that is a labelled pill. Stored because
    /// it is wider than the others, so the rects depend on it.
    pub active: LeftPanelTab,
}

impl SlidesPanelTabs {
    /// Lay the tab row across the top of `panel`, left to right: the
    /// active tab as `[glyph label]`, the rest as their glyph, the close
    /// button's place kept free at the end.
    ///
    /// Reads the label widths [`paint`](Self::paint) measured, so the
    /// hit-test resolves the painted rects without a backend.
    pub fn new(panel: Rect, active: LeftPanelTab, tabs: &SlidesTabRow<'_>) -> Self {
        Self::with(panel, active, tabs, &mut LabelWidths::cached())
    }

    /// [`new`](Self::new) against `widths`: measuring at paint, cached at
    /// hit-test.
    fn with(
        panel: Rect,
        active: LeftPanelTab,
        tabs: &SlidesTabRow<'_>,
        widths: &mut LabelWidths<'_>,
    ) -> Self {
        let m = tabs.density.metrics();
        let row = Rect {
            origin: panel.origin,
            size: Point2D::new(panel.size.x, m.panel_tab_row_height),
        };
        let y = row.origin.y + (row.size.y - m.panel_tab_size) / 2.0;
        let shown = tabs.tabs();
        let step = m.panel_tab_size + m.panel_tab_gap;
        let others = shown.len().saturating_sub(1) as f32 * step;
        // Left of the close button, which sits at the same inset.
        let room = row.size.x - m.panel_tab_inset * 2.0 - step - others;
        let label_w = widths.chrome_weighted(tabs.label(active), m.panel_tab_text_size, TAB_WEIGHT);
        let around_label = ACTIVE_PAD_X * 2.0 + m.panel_tab_icon_size + ICON_LABEL_GAP;
        // A label with no room to say anything leaves the glyph alone.
        let active_w = if room - around_label < label_w.min(MIN_LABEL_W) {
            m.panel_tab_size
        } else {
            (around_label + label_w).min(room)
        };
        let mut rects = [None; MAX_TABS];
        let mut x = row.origin.x + m.panel_tab_inset;
        for (slot, tab) in rects.iter_mut().zip(shown) {
            let w = if tab == active {
                active_w
            } else {
                m.panel_tab_size
            };
            *slot = Some((tab, Rect::xywh(x, y, w, m.panel_tab_size)));
            x += w + m.panel_tab_gap;
        }
        Self { row, rects, active }
    }

    /// The close button that ends the row of a panel at `panel`.
    pub fn close_button(panel: Rect, density: ChromeDensity) -> Rect {
        let m = density.metrics();
        let size = m.panel_tab_size;
        Rect::xywh(
            panel.origin.x + panel.size.x - m.panel_tab_inset - size,
            panel.origin.y + (m.panel_tab_row_height - size) / 2.0,
            size,
            size,
        )
    }

    fn shown(&self) -> impl Iterator<Item = (LeftPanelTab, Rect)> + '_ {
        self.rects.iter().flatten().copied()
    }

    /// The rect `tab` occupies, or `Rect::ZERO` when this document does
    /// not show it.
    pub fn rect_of(&self, tab: LeftPanelTab) -> Rect {
        self.shown()
            .find(|(candidate, _)| *candidate == tab)
            .map_or(Rect::ZERO, |(_, rect)| rect)
    }

    /// Which tab `point` lands on, or `None` when it is off the row or
    /// between tabs.
    pub fn hit(&self, point: Point2D) -> Option<SlidesPanelTarget> {
        if !contains(self.row, point) {
            return None;
        }
        self.shown()
            .find(|(_, rect)| contains(*rect, point))
            .map(|(tab, _)| tab.target())
    }

    /// The rail below the tab row — what the tab on show gets.
    pub fn content_rect(&self, panel: Rect) -> Rect {
        let row_height = self.row.size.y;
        Rect {
            origin: Point2D::new(panel.origin.x, panel.origin.y + row_height),
            size: Point2D::new(panel.size.x, (panel.size.y - row_height).max(0.0)),
        }
    }

    /// Paint the tab row. `hover` is whichever tab the cursor is over,
    /// if any.
    ///
    /// The labels MUST be the same set `new` was given — they decide
    /// the pill's width there and are drawn inside it here.
    ///
    /// The host resolves `self` before it has a backend, so on the first
    /// frame that shows a label its pill is still an estimate. The row is
    /// therefore laid out again here from measured widths: what is painted
    /// is always what the next hit-test resolves. The other tabs' labels
    /// are measured too, so the row is already right when one of them
    /// becomes active.
    pub fn paint(
        &self,
        cx: &mut PaintCx<'_>,
        theme: &Theme,
        hover: Option<SlidesPanelTarget>,
        tabs: &SlidesTabRow<'_>,
    ) {
        let m = tabs.density.metrics();
        let font = m.panel_tab_text_size;
        cx.backend.fill_rect(self.row, theme.card);
        cx.backend.fill_rect(
            Rect::xywh(
                self.row.origin.x,
                self.row.origin.y + self.row.size.y - 1.0,
                self.row.size.x,
                1.0,
            ),
            theme.border,
        );
        let mut widths = LabelWidths::measuring(cx.backend);
        for tab in tabs.tabs() {
            widths.chrome_weighted(tabs.label(tab), font, TAB_WEIGHT);
        }
        let measured = Self::with(self.row, self.active, tabs, &mut widths);
        for (tab, rect) in measured.shown() {
            let selected = self.active == tab;
            let hovered = hover == Some(tab.target());
            if selected || hovered {
                let fill = if selected {
                    theme.muted
                } else {
                    theme.button_hover
                };
                cx.backend.fill_round_rect(rect, m.panel_tab_radius, fill);
            }
            let color = if selected || hovered {
                theme.foreground
            } else {
                theme.muted_foreground
            };
            // A glyph alone sits in the middle of its square; the pill reads
            // from its left edge.
            let labelled = rect.size.x > m.panel_tab_size;
            let (size, icon_x) = if labelled {
                (m.panel_tab_icon_size, rect.origin.x + ACTIVE_PAD_X)
            } else {
                let size = m.panel_tab_icon_size + ICON_ONLY_EXTRA;
                (size, rect.origin.x + (rect.size.x - size) / 2.0)
            };
            draw_icon(
                cx.backend,
                tab_icon(tab),
                Point2D::new(icon_x, rect.origin.y + (rect.size.y - size) / 2.0),
                size,
                color,
                1.6,
            );
            if labelled {
                let label_x = icon_x + size + ICON_LABEL_GAP;
                let label = LabelWidths::measuring(cx.backend).fit(
                    tabs.label(tab),
                    rect.origin.x + rect.size.x - ACTIVE_PAD_X - label_x,
                    font,
                    CHROME_FONT_FAMILY,
                    TAB_WEIGHT,
                );
                cx.backend.draw_text(
                    &TextLayout::single_run(
                        &label,
                        CHROME_FONT_FAMILY,
                        font,
                        color.to_jian(),
                        Point2D::ZERO,
                    )
                    .with_font_weight(TAB_WEIGHT),
                    Point2D::new(label_x, jian_widgets::centered_text_baseline_y(rect, font)),
                );
            }
        }
    }
}
