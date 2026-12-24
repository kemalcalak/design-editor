//! `ComponentBrowserPanel` — the left rail's Components tab (#30).
//!
//! Lists every UIKit component the editor ships with (plus imported
//! kits), grouped by category pills that wrap onto as many lines as the
//! rail needs, above a scrolling two-column card grid. Clicking a card
//! queues an instantiate request the host drains against the viewport
//! centre. It used to be a draggable floating panel; it now fills the
//! rail's body, so it has no close button and no drag. The panel is
//! platform-free: the host paints it into the rail body, maps a click
//! to a [`ComponentBrowserHit`], and owns the insert.

use crate::theme::Theme;
use crate::widgets::button::paint_button_feedback_wash;
use crate::widgets::component_browser_pills::CATEGORIES;
use crate::widgets::editor_state_ext::theme_for;
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::property_panel_text_input::paint_text_input_view;
use crate::widgets::text_metrics::CHROME_FONT_FAMILY;
use crate::widgets::{draw_icon, Icon, PaintCx};
use crate::{Color, Point2D, Rect, TextLayout};
use de_editor_core::{
    ButtonPressTarget, ComponentBrowserButton, ComponentCategory, EditorState, KitComponent,
    Locale, UIKit,
};

pub(in crate::widgets) const PAD: f32 = 14.0;
pub(in crate::widgets) const HEADER_H: f32 = 40.0;
const SEARCH_H: f32 = 42.0;
/// The "Kit:" filter row below the header (TS kit-selector row).
pub(in crate::widgets) const KIT_ROW_H: f32 = 28.0;
/// One imported-kit management row (name / count / delete).
pub(in crate::widgets) const IMPORTED_ROW_H: f32 = 24.0;
const CLOSE_BTN: f32 = 24.0;
/// Gap between the header action buttons (TS `gap-1`).
const HEADER_BTN_GAP: f32 = 4.0;
const CARD_GAP: f32 = 8.0;
const CARD_COLS: usize = 2;
const CARD_H: f32 = 96.0;
/// Card preview-rect inset from the card edges.
const PREVIEW_INSET: f32 = 10.0;
/// Least gap between a card's edge and its name.
const CARD_LABEL_INSET: f32 = 4.0;

// Test-only call counter for `ComponentBrowserPanel::filtered` — lets
// tests prove a single `hit_test` / `paint` pass filters the kit set
// exactly once instead of the pre-fix 2× (see `filtered`'s doc
// comment for why this stays a within-call dedup rather than a
// cross-frame cache).
#[cfg(test)]
thread_local! {
    static FILTERED_CALL_COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn filtered_call_count() -> u64 {
    FILTERED_CALL_COUNT.with(std::cell::Cell::get)
}

/// What a click landed on inside the Component-Browser panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComponentBrowserHit {
    /// The header Download button — queue a kit export (TS
    /// `handleExport`).
    ExportKit,
    /// The header Upload button — queue a kit import (TS
    /// `handleImport`).
    ImportKit,
    /// The kit-filter dropdown control — open / dismiss the popover.
    ToggleKitPicker,
    /// A kit-picker popover row — set the kit filter (`None` = All).
    SelectKitFilter(Option<String>),
    /// The Trash button on an imported-kit row — arm the inline
    /// delete confirmation (TS `setConfirmDeleteKitId`).
    RequestDeleteKit(String),
    /// The inline Delete confirm button — remove the kit (TS
    /// `handleDeleteKit`).
    ConfirmDeleteKit(String),
    /// The inline Cancel button — disarm the confirmation.
    CancelDeleteKit,
    /// The Libraries section (#15): link, reload or unlink a library file.
    Library(de_editor_core::LibraryPanelAction),
    /// The search box — give it the keyboard.
    FocusSearch,
    /// A category pill — set the active category filter.
    SelectCategory(Option<ComponentCategory>),
    /// A component card — queue an instantiate of `(kit_id, comp_id)`.
    InsertComponent(String, String),
    /// Inside the panel but not on an interactive target.
    Inside,
}

/// The Components tab, built from an [`EditorState`].
/// Field visibility is widgets-scoped so the kit-management strip
/// (`component_browser_kits.rs`, sibling at the 800-line cap) can
/// share geometry + state.
pub struct ComponentBrowserPanel<'a> {
    pub(in crate::widgets) state: &'a EditorState,
    pub(in crate::widgets) theme: Theme,
    pub(in crate::widgets) locale: Locale,
    /// Currently-active category filter (`None` = All).
    pub(in crate::widgets) active_category: Option<ComponentCategory>,
    /// Which target the cursor is over — drives the hover wash.
    pub(in crate::widgets) hover: Option<ComponentBrowserButton>,
    /// Which Component-Browser button is actively pressed.
    pub(in crate::widgets) pressed: Option<ComponentBrowserButton>,
    /// Frame clock for the search field's caret blink.
    pub(in crate::widgets) now_ms: u64,
    /// [`Self::visible_categories`], scanned once per build: the pill
    /// layout feeds every rect below it (search, grid, cards), so one
    /// paint or hit-test asks for it several times.
    categories: std::cell::OnceCell<Vec<(Option<ComponentCategory>, &'static str)>>,
}

impl<'a> ComponentBrowserPanel<'a> {
    /// Build the panel for the editor, or `None` when the rail is not
    /// showing the Components tab. Non-paint callers (hit-test) don't need
    /// the caret clock and pass `0`.
    pub fn for_editor(state: &'a EditorState) -> Option<ComponentBrowserPanel<'a>> {
        Self::for_editor_at(state, 0)
    }

    /// Build the panel with a frame clock so the search caret blinks.
    pub fn for_editor_at(state: &'a EditorState, now_ms: u64) -> Option<ComponentBrowserPanel<'a>> {
        if !crate::widgets::host_canvas_geometry::components_tab_on_show(state) {
            return None;
        }
        Some(ComponentBrowserPanel {
            state,
            theme: theme_for(&state.editor_ui),
            locale: state.editor_ui.effective_locale(),
            active_category: state.editor_ui.component_browser_category,
            hover: state.editor_ui.component_browser_hover,
            pressed: match state.editor_ui.pressed_button {
                Some(ButtonPressTarget::ComponentBrowser(button)) => Some(button),
                _ => None,
            },
            now_ms,
            categories: std::cell::OnceCell::new(),
        })
    }

    /// Resolve a pointer to a hoverable target (close / category pill /
    /// card). Shares the same `close_rect` / `pill_rects` / `card_rects`
    /// geometry as [`Self::hit_test`] so the wash lands on the clicked
    /// area; cards are index-addressable so no string ids are needed.
    pub fn hover_at(&self, panel: Rect, point: Point2D) -> Option<ComponentBrowserButton> {
        use ComponentBrowserButton as B;
        if !panel.contains(point) {
            return None;
        }
        // The open kit-picker popover sits over everything else.
        if self.state.editor_ui.component_browser_kit_picker_open {
            return self.hover_kit_picker(panel, point);
        }
        if Self::import_rect(panel).contains(point) {
            return Some(B::ImportKit);
        }
        if Self::export_rect(panel).contains(point) {
            return Some(B::ExportKit);
        }
        if point.y <= panel.origin.y + HEADER_H {
            return None;
        }
        if let Some(hover) = self
            .hover_kit_strip(panel, point)
            .or_else(|| self.hover_library_strip(panel, point))
        {
            return Some(hover);
        }
        for (rect, cat) in self.pill_rects(panel) {
            if rect.contains(point) {
                return Some(B::Category(cat));
            }
        }
        if point.y < self.grid_clip_top(panel) {
            return None;
        }
        let count = self.filtered().len();
        self.card_rects(panel, count)
            .into_iter()
            .position(|r| r.contains(point))
            .map(B::Card)
    }

    pub(in crate::widgets) fn t(&self, key: &'static str) -> &'static str {
        crate::i18n::translate(self.locale, key)
    }

    pub(in crate::widgets) fn is_pressed(&self, button: ComponentBrowserButton) -> bool {
        self.pressed == Some(button)
    }

    /// Vertical space the kit strip (filter row + imported-kit rows)
    /// occupies between the header and the category pills.
    pub(in crate::widgets) fn kit_strip_height(&self) -> f32 {
        KIT_ROW_H + self.imported_kits().len() as f32 * IMPORTED_ROW_H
    }

    /// The kit strip plus the Libraries section below it.
    pub(in crate::widgets) fn strips_height(&self) -> f32 {
        self.kit_strip_height() + self.library_strip_height()
    }

    /// The kits the panel browses — built-in + imported, load order.
    pub(in crate::widgets) fn kits(&self) -> &[UIKit] {
        &self.state.ui_kits
    }

    /// Imported (non-built-in) kits, in load order — the management
    /// rows under the kit-filter row (TS `importedKits`).
    pub(in crate::widgets) fn imported_kits(&self) -> Vec<&UIKit> {
        self.state.ui_kits.iter().filter(|k| !k.built_in).collect()
    }

    /// Categories actually present across the in-scope kits — pills
    /// for empty categories are hidden. "All" is always shown. The
    /// active kit filter narrows the scope when set.
    pub(in crate::widgets) fn visible_categories(
        &self,
    ) -> &[(Option<ComponentCategory>, &'static str)] {
        self.categories.get_or_init(|| self.scan_categories())
    }

    fn scan_categories(&self) -> Vec<(Option<ComponentCategory>, &'static str)> {
        let kit_filter = self.state.editor_ui.component_browser_kit_id.as_deref();
        let mut have = std::collections::HashSet::new();
        for kit in self.kits() {
            if let Some(want) = kit_filter {
                if kit.id != want {
                    continue;
                }
            }
            for comp in &kit.components {
                have.insert(comp.category);
            }
        }
        CATEGORIES
            .iter()
            .copied()
            .filter(|(c, _)| c.is_none() || c.is_some_and(|cat| have.contains(&cat)))
            .collect()
    }

    /// Walk every loaded kit yielding `(kit_id, component)` pairs the
    /// current filters admit (category pill, kit selector, search
    /// query — name + tags substring-match). Paint + hit-test share
    /// this so indices into the card grid agree. Widgets-scoped so the
    /// kit-strip sibling's tests can assert the kit filter narrows it.
    ///
    /// NOT cross-frame cached (unlike the icon / font-picker / design-md
    /// caches). `ComponentBrowserPanel` is rebuilt fresh from
    /// `EditorState` every frame (no persistent owner survives across
    /// frames), and `self.kits()` (`EditorState::ui_kits`) carries no
    /// revision/generation counter to key a memo on cheaply. A coarse
    /// substitute (id/len fingerprint) would risk serving one
    /// document's rows to another that coincidentally fingerprints the
    /// same on a shared thread — exactly the collision
    /// `layer_panel_cache` documents guarding against with real
    /// per-document revisions. A true value-equality key is no
    /// cheaper than recomputing: `KitComponent::template` is a full
    /// `PenNode` tree, so comparing `Vec<UIKit>` by value costs about
    /// as much as the filter walk itself. So this one is intentionally
    /// left uncached across frames; only the redundant *within-one-call*
    /// invocations are fixed below (`card_rects` now takes a
    /// caller-computed `count` instead of re-deriving it).
    pub(in crate::widgets) fn filtered(&self) -> Vec<(&str, &KitComponent)> {
        #[cfg(test)]
        FILTERED_CALL_COUNT.with(|c| c.set(c.get() + 1));
        let query = self
            .state
            .editor_ui
            .component_browser_search
            .trim()
            .to_lowercase();
        let kit_filter = self.state.editor_ui.component_browser_kit_id.as_deref();
        let mut out: Vec<(&str, &KitComponent)> = Vec::new();
        for kit in self.kits() {
            if let Some(want) = kit_filter {
                if kit.id != want {
                    continue;
                }
            }
            for comp in &kit.components {
                if let Some(active) = self.active_category {
                    if comp.category != active {
                        continue;
                    }
                }
                if !query.is_empty()
                    && !comp.name.to_lowercase().contains(&query)
                    && !comp.tags.iter().any(|t| t.to_lowercase().contains(&query))
                {
                    continue;
                }
                // A kit set (#368) is one card: its first member stands for
                // it, found through any member.
                let shown = match de_editor_core::kit_sets::kit_set_of(&kit.id, &comp.id) {
                    Some((spec, _)) => {
                        let first = spec.members[0].1;
                        match kit.components.iter().find(|c| c.id == first) {
                            Some(first) => first,
                            None => comp,
                        }
                    }
                    None => comp,
                };
                if !out
                    .iter()
                    .any(|(id, c)| *id == kit.id.as_str() && std::ptr::eq(*c, shown))
                {
                    out.push((kit.id.as_str(), shown));
                }
            }
        }
        out
    }

    /// Upload — import a kit file (the header's right-most button).
    pub(in crate::widgets) fn import_rect(panel: Rect) -> Rect {
        let y = panel.origin.y + (HEADER_H - CLOSE_BTN) / 2.0;
        Rect {
            origin: Point2D::new(panel.origin.x + panel.size.x - PAD - CLOSE_BTN, y),
            size: Point2D::new(CLOSE_BTN, CLOSE_BTN),
        }
    }

    /// Download — export the document's components as a kit (left of
    /// the import button).
    pub(in crate::widgets) fn export_rect(panel: Rect) -> Rect {
        let import = Self::import_rect(panel);
        Rect {
            origin: Point2D::new(
                import.origin.x - HEADER_BTN_GAP - CLOSE_BTN,
                import.origin.y,
            ),
            size: Point2D::new(CLOSE_BTN, CLOSE_BTN),
        }
    }

    /// The search box.
    fn search_rect(&self, panel: Rect) -> Rect {
        Rect {
            origin: Point2D::new(
                panel.origin.x + PAD,
                panel.origin.y + HEADER_H + self.strips_height() + self.pills_height(panel) + 8.0,
            ),
            size: Point2D::new(panel.size.x - PAD * 2.0, 28.0),
        }
    }

    /// Top edge of the (clipped) card grid region.
    fn grid_clip_top(&self, panel: Rect) -> f32 {
        panel.origin.y + HEADER_H + self.strips_height() + self.pills_height(panel) + SEARCH_H
    }

    /// How far the card grid can scroll for `count` cards in `panel`.
    pub fn max_scroll(&self, panel: Rect, count: usize) -> f32 {
        let rows = count.div_ceil(CARD_COLS) as f32;
        let content = CARD_GAP + rows * (CARD_H + CARD_GAP);
        let visible = panel.origin.y + panel.size.y - self.grid_clip_top(panel);
        (content - visible).max(0.0)
    }

    /// The scroll ceiling for the panel's current filter — what the hosts
    /// clamp a wheel step against.
    pub fn current_max_scroll(&self, panel: Rect) -> f32 {
        self.max_scroll(panel, self.filtered().len())
    }

    /// Card slot rects, in row-major order — paint + hit-test share
    /// this so a click maps onto the right component index. `count`
    /// is the caller's already-computed `self.filtered().len()` —
    /// passed in instead of recomputed here so a single paint / hit-test
    /// pass filters the kit set exactly once (see `filtered`'s doc
    /// comment for why this stays a within-call dedup rather than a
    /// cross-frame cache).
    fn card_rects(&self, panel: Rect, count: usize) -> Vec<Rect> {
        let left = panel.origin.x + PAD;
        let scroll = self
            .state
            .editor_ui
            .component_browser_scroll
            .offset
            .clamp(0.0, self.max_scroll(panel, count));
        let top = self.grid_clip_top(panel) + CARD_GAP - scroll;
        let cols = CARD_COLS as f32;
        let inner_w = panel.size.x - PAD * 2.0;
        let card_w = (inner_w - CARD_GAP * (cols - 1.0)) / cols;
        (0..count)
            .map(|i| {
                let row = (i / CARD_COLS) as f32;
                let col = (i % CARD_COLS) as f32;
                Rect {
                    origin: Point2D::new(
                        left + col * (card_w + CARD_GAP),
                        top + row * (CARD_H + CARD_GAP),
                    ),
                    size: Point2D::new(card_w, CARD_H),
                }
            })
            .collect()
    }

    /// Map a click at `point` onto a [`ComponentBrowserHit`].
    pub fn hit_test(&self, panel: Rect, point: Point2D) -> Option<ComponentBrowserHit> {
        if !panel.contains(point) {
            return None;
        }
        // While the kit-filter popover is open it behaves like a
        // native `<select>`: a click either picks an option or
        // dismisses the popover, nothing else fires.
        if self.state.editor_ui.component_browser_kit_picker_open {
            return Some(self.hit_test_kit_picker(panel, point));
        }
        if Self::import_rect(panel).contains(point) {
            return Some(ComponentBrowserHit::ImportKit);
        }
        if Self::export_rect(panel).contains(point) {
            return Some(ComponentBrowserHit::ExportKit);
        }
        if point.y <= panel.origin.y + HEADER_H {
            return Some(ComponentBrowserHit::Inside);
        }
        if self.search_rect(panel).contains(point) {
            return Some(ComponentBrowserHit::FocusSearch);
        }
        if let Some(hit) = self
            .hit_test_kit_strip(panel, point)
            .or_else(|| self.hit_test_library_strip(panel, point))
        {
            return Some(hit);
        }
        for (rect, cat) in self.pill_rects(panel) {
            if rect.contains(point) {
                return Some(ComponentBrowserHit::SelectCategory(cat));
            }
        }
        if point.y < self.grid_clip_top(panel) {
            return Some(ComponentBrowserHit::Inside);
        }
        let filtered = self.filtered();
        for (i, rect) in self
            .card_rects(panel, filtered.len())
            .into_iter()
            .enumerate()
        {
            if rect.contains(point) {
                let (kit_id, comp) = &filtered[i];
                return Some(ComponentBrowserHit::InsertComponent(
                    kit_id.to_string(),
                    comp.id.clone(),
                ));
            }
        }
        Some(ComponentBrowserHit::Inside)
    }

    /// Paint the tab into the rail body `rect`.
    pub fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        // Every rect below is resolved from the widths this keeps, here
        // and in the hit-test.
        self.measure_labels(cx.backend);
        cx.backend.fill_rect(rect, self.theme.card);

        // Header: title + kit actions.
        self.text(
            cx,
            self.t("componentBrowser.title"),
            rect.origin.x + PAD,
            rect.origin.y + HEADER_H / 2.0 + 4.0,
            13.0,
            self.theme.foreground,
        );
        // Header kit actions — Download (export) + Upload (import),
        // TS `component-browser-panel.tsx` header buttons.
        for (btn, icon, hover_target) in [
            (
                Self::export_rect(rect),
                Icon::Download,
                de_editor_core::ComponentBrowserButton::ExportKit,
            ),
            (
                Self::import_rect(rect),
                Icon::Upload,
                de_editor_core::ComponentBrowserButton::ImportKit,
            ),
        ] {
            let hovered = self.hover == Some(hover_target);
            let pressed = self.is_pressed(hover_target);
            jian_widgets::components::icon_button::IconButton {
                icon_paths: icon.paths(),
                hovered,
                pressed,
                active: false,
                enabled: true,
                icon_size: CLOSE_BTN - 10.0,
                stroke_width: 1.5,
            }
            .paint(
                cx.backend,
                btn,
                &crate::widgets::button::tokens_from_theme(&self.theme),
            );
        }
        cx.backend.fill_rect(
            Rect {
                origin: Point2D::new(rect.origin.x, rect.origin.y + HEADER_H),
                size: Point2D::new(rect.size.x, 1.0),
            },
            self.theme.border,
        );

        // Kit-filter row + imported-kit management rows (sibling file).
        self.paint_kit_strip(cx, rect);
        self.paint_library_strip(cx, rect);

        // Search field. The hosts route keyboard input to this filter
        // while it holds the focus (`component_browser_search_focused`).
        let search_rect = self.search_rect(rect);
        let search_focused = self.state.editor_ui.component_browser_search_focused;
        cx.backend
            .fill_round_rect(search_rect, 6.0, self.theme.muted);
        cx.backend
            .stroke_round_rect(search_rect, 6.0, self.theme.border, 1.0);
        draw_icon(
            cx.backend,
            Icon::Search,
            Point2D::new(search_rect.origin.x + 8.0, search_rect.origin.y + 7.0),
            14.0,
            self.theme.muted_foreground,
            1.4,
        );
        // Value + placeholder + caret + select-all highlight render through the
        // unified jian TextInputView (one caret implementation, family-aware so
        // it doesn't drift). The buffer is rebuilt from the filter String each
        // frame.
        let placeholder = self.t("componentBrowser.searchComponents");
        let mut search_input = jian_core::text_input::TextInputState::with_text(
            self.state.editor_ui.component_browser_search.clone(),
        );
        // Anchor the blink to this frame so the caret stays visible while the
        // box is focused (the buffer is rebuilt each frame, so there is no
        // per-keystroke anchor to thread).
        search_input.touch(self.now_ms);
        if self.state.editor_ui.component_browser_select_all && !search_input.text().is_empty() {
            search_input.select_all();
        }
        paint_text_input_view(
            cx,
            &self.theme,
            &search_input,
            search_rect,
            12.0,
            30.0,
            search_rect.origin.y + 19.0,
            self.now_ms,
            placeholder,
            search_focused,
        );

        self.paint_pills(cx, rect);
        let clip_top = self.grid_clip_top(rect);
        cx.backend.fill_rect(
            Rect {
                origin: Point2D::new(rect.origin.x, clip_top),
                size: Point2D::new(rect.size.x, 1.0),
            },
            self.theme.border,
        );

        // Card grid — clip so an over-tall component list cannot bleed
        // past the panel foot.
        cx.backend.save();
        cx.backend.clip_rect(Rect {
            origin: Point2D::new(rect.origin.x, clip_top + 1.0),
            size: Point2D::new(
                rect.size.x,
                (rect.origin.y + rect.size.y - clip_top - 1.0).max(0.0),
            ),
        });
        let filtered = self.filtered();
        if filtered.is_empty() {
            self.text(
                cx,
                self.t("componentBrowser.empty"),
                rect.origin.x + rect.size.x / 2.0 - 60.0,
                clip_top + 40.0,
                12.0,
                self.theme.muted_foreground,
            );
        } else {
            for (i, ((kit_id, comp), card_rect)) in filtered
                .iter()
                .zip(self.card_rects(rect, filtered.len()))
                .enumerate()
            {
                let target = ComponentBrowserButton::Card(i);
                let hovered = self.hover == Some(target);
                let label = self.card_label(kit_id, comp);
                let pressed = self.is_pressed(target);
                self.paint_card(cx, card_rect, comp, &label, hovered, pressed);
            }
        }
        cx.backend.restore();

        // Kit-filter popover paints last so it overlays the strip and
        // anything below it.
        if self.state.editor_ui.component_browser_kit_picker_open {
            self.paint_kit_picker(cx, rect);
        }
    }

    /// Paint one component card — surface fill + a tinted preview rect
    /// hinting at the component's footprint + the component name.
    fn paint_card(
        &self,
        cx: &mut PaintCx<'_>,
        rect: Rect,
        comp: &KitComponent,
        name: &str,
        hovered: bool,
        pressed: bool,
    ) {
        cx.backend.fill_round_rect(rect, 8.0, self.theme.muted);
        paint_button_feedback_wash(cx.backend, &self.theme, rect, 8.0, hovered, pressed);
        cx.backend
            .stroke_round_rect(rect, 8.0, self.theme.border, 1.0);
        // Preview rect — scaled down to fit, anchored centre-top.
        let avail_w = rect.size.x - PREVIEW_INSET * 2.0;
        let avail_h = rect.size.y - PREVIEW_INSET * 2.0 - 18.0;
        let scale = (avail_w / comp.width.max(1.0))
            .min(avail_h / comp.height.max(1.0))
            .clamp(0.1, 1.0);
        let pw = (comp.width * scale).max(8.0);
        let ph = (comp.height * scale).max(2.0);
        let preview = Rect {
            origin: Point2D::new(
                rect.origin.x + (rect.size.x - pw) / 2.0,
                rect.origin.y + PREVIEW_INSET,
            ),
            size: Point2D::new(pw, ph),
        };
        // `accent` is the card surface itself in the chrome palette, so the
        // footprint takes the border tone to stay visible.
        cx.backend.fill_round_rect(preview, 4.0, self.theme.border);
        // Component name.
        let mut widths = LabelWidths::measuring(cx.backend);
        let label = widths.fit_chrome(name, rect.size.x - CARD_LABEL_INSET * 2.0, 11.0);
        let label_w = widths.chrome(&label, 11.0);
        self.text(
            cx,
            &label,
            rect.origin.x + (rect.size.x - label_w) / 2.0,
            rect.origin.y + rect.size.y - 10.0,
            11.0,
            self.theme.foreground,
        );
    }

    pub(in crate::widgets) fn text(
        &self,
        cx: &mut PaintCx<'_>,
        s: &str,
        x: f32,
        baseline: f32,
        size: f32,
        color: Color,
    ) {
        let layout = TextLayout::single_run(
            s,
            CHROME_FONT_FAMILY,
            size,
            (color).to_jian(),
            Point2D::new(0.0, 0.0),
        );
        cx.backend.draw_text(&layout, Point2D::new(x, baseline));
    }
}

#[cfg(test)]
#[path = "component_browser_panel_tests.rs"]
mod tests;
