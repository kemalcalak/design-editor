//! `PropertyPanel` painting — the `Widget` impl (tab strip, section
//! stack, action feedback wash, every anchored popover) plus the
//! out-of-rail overlay pass hosts call late in composition.
//!
//! Split out of `property_panel.rs` to keep both files under the
//! design-editor 800-line cap.

use super::{action_wash_rect, PropertyPanel, PropertyPanelAction};
use crate::widgets::button::paint_button_feedback_wash;
use crate::widgets::property_panel_cut_labels as cut_labels;
use crate::widgets::property_panel_sections as sections;
use crate::widgets::{LayoutBox, LayoutCx, PaintCx, Widget, WidgetId};
use crate::{Point2D, Rect};

impl Widget for PropertyPanel {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn layout(&self, cx: &LayoutCx) -> LayoutBox {
        // Vertical extent is "as much as you give me" — the host
        // clips at the rail rect. Reporting 800 here is just a
        // placeholder for the abstract widget tree.
        LayoutBox {
            rect: Rect {
                origin: Point2D::new(0.0, 0.0),
                size: Point2D::new(cx.available_width, 800.0),
            },
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        self.paint_body(cx, rect);
        self.paint_menus(cx, rect);
    }

    fn access_node(&self) -> accesskit::Node {
        let mut node = accesskit::Node::new(accesskit::Role::Group);
        node.set_label(if self.page_only {
            self.page_name.clone()
        } else {
            self.snapshot.kind.clone()
        });
        node
    }
}

impl PropertyPanel {
    /// The header and the sections, clipped to [`Self::card_rect`]. `rect`
    /// is the panel's whole slot, as in every other method here; a host
    /// rounds the card's corners around this and paints
    /// [`Self::paint_menus`] after it, outside the card.
    pub fn paint_body(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        let _density = self.density_scope();
        cut_labels::begin();
        // The hairline is the floating card's (#86): hosts paint the panel
        // through `floating_panels::paint_card`.
        let card = self.card_rect(rect);
        cx.backend.fill_rect(card, self.theme.card);

        let x = rect.origin.x;
        let w = rect.size.x;
        // The header is pinned to the panel top — painted fixed, above
        // (and never scrolled with) the section content.
        {
            use crate::widgets::property_panel_header::{
                node_header, paint_panel_header, PanelHeader,
            };
            let code = matches!(self.tab, de_editor_core::PropertyTab::Code);
            let page_kind = de_i18n::translate(self.locale, "property.page");
            let header = if code {
                PanelHeader::Code {
                    title: self.labels.tab_code,
                }
            } else if self.page_only {
                PanelHeader::Node {
                    icon: crate::widgets::icons::Icon::FileText,
                    accent: self.theme.primary,
                    title: if self.page_name.is_empty() {
                        page_kind
                    } else {
                        self.page_name.as_str()
                    },
                    kind: page_kind,
                    create_component: false,
                }
            } else {
                node_header(
                    &self.theme,
                    &self.snapshot,
                    &self.labels,
                    self.header_create_component(),
                )
            };
            let close_hovered = code && self.close_hovered;
            paint_panel_header(cx, &self.theme, rect, &header, close_hovered);
        }
        let tab_bottom =
            rect.origin.y + crate::widgets::property_panel_inputs::panel_header_height();
        let edit_ctx = sections::EditContext {
            focus: self.focus,
            draft: self.draft.as_str(),
            input: &self.input,
            caret: self.caret_pos,
            select_all: self.select_all,
            now_ms: self.now_ms,
        };
        let caps = self.capabilities();
        if matches!(self.tab, de_editor_core::PropertyTab::Code) {
            crate::widgets::property_panel_code::paint_code_panel_in_panel_with_locale_pressed_and_touch(
                cx,
                &self.theme,
                &self.codegen,
                self.locale,
                rect,
                self.now_ms,
                self.codegen_pressed,
            );
            return;
        }
        if self.page_only {
            cx.backend.save();
            cx.backend.clip_rect(Rect {
                origin: Point2D::new(x, tab_bottom),
                size: Point2D::new(w, (card.origin.y + card.size.y - tab_bottom).max(0.0)),
            });
            crate::widgets::property_panel_page::paint_page_inspector(
                cx,
                &self.theme,
                &edit_ctx,
                self.locale,
                self.page_background.as_deref(),
                rect,
            );
            cx.backend.restore();
            return;
        }
        // Section content scrolls below the pinned tab strip; clip it
        // so a scrolled-up section can't paint over the tabs or bleed
        // onto the neighbouring rail. Overlays (fill / export pickers)
        // anchor to `scrolled` — the same shifted rect the layout
        // walker uses (it adds `panel_header_height()`), so paint + hit-test of
        // the sections agree.
        cx.backend.save();
        cx.backend.clip_rect(Rect {
            origin: Point2D::new(x, tab_bottom),
            size: Point2D::new(w, (card.origin.y + card.size.y - tab_bottom).max(0.0)),
        });
        let scroll = self.effective_scroll(rect);
        let scrolled = Rect {
            origin: Point2D::new(rect.origin.x, rect.origin.y - scroll),
            size: rect.size,
        };
        // Each section paints from its shared top (#83) — the origin the
        // action and input walkers use — and debug builds check that the
        // section above ended exactly there.
        let tops = self.section_tops(scrolled);
        let visible = self.visible_sections();
        let mut y = tops.scale;
        if let Some(summary) = self.snapshot.scale.as_ref() {
            y = crate::widgets::property_panel_scale::paint_scale_section(
                cx,
                &self.theme,
                &edit_ctx,
                summary,
                de_i18n::translate(self.locale, "scale.title"),
                x,
                y,
                w,
            );
        }
        section_start(y, tops.component, "scale");
        y = self.paint_component_sections(cx, &edit_ctx, &tops, rect);
        y = section_start(y, tops.position, "component");
        // Multi-select panel presses are inert (`hit.rs`), so the buttons
        // only show for one node; Shift+H / Shift+V flip a multi-selection.
        y = crate::widgets::property_panel_position::paint(
            cx,
            &self.theme,
            &self.snapshot,
            &edit_ctx,
            &self.labels,
            !self.is_multi,
            x,
            y,
            w,
        );
        y = section_start(y, tops.layout, "position");
        let layout_shape = crate::widgets::property_panel_flex::LayoutShape::of(&visible);
        y = crate::widgets::property_panel_flex::paint(
            cx,
            &self.theme,
            &self.snapshot,
            &edit_ctx,
            &self.labels,
            self.locale,
            layout_shape,
            visible.size_modes,
            x,
            y,
            w,
        );
        y = section_start(y, tops.icon, "layout");
        if self.snapshot.icon.is_some() {
            y = crate::widgets::property_panel_icon::paint_icon_section(
                cx,
                &self.theme,
                &self.snapshot,
                self.locale,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.text, "icon");
        if caps.text && self.snapshot.text.is_some() {
            y = crate::widgets::property_panel_text::paint_text_section(
                cx,
                &self.theme,
                &self.snapshot,
                &edit_ctx,
                self.locale,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.widget, "text");
        if self.snapshot.widget.is_some() {
            y = crate::widgets::property_panel_widget::paint_widget_section(
                cx,
                &self.theme,
                &self.snapshot,
                &edit_ctx,
                self.locale,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.annotation, "widget");
        if self.snapshot.annotation.is_some() {
            y = crate::widgets::property_panel_annotation::paint_annotation_section(
                cx,
                &self.theme,
                &self.snapshot,
                &edit_ctx,
                self.locale,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.script, "annotation");
        if self.snapshot.script.is_some() {
            y = crate::widgets::property_panel_script::paint_script_section(
                cx,
                &self.theme,
                &self.snapshot,
                &edit_ctx,
                self.locale,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.browser, "script");
        if self.snapshot.browser.is_some() {
            y = crate::widgets::property_panel_browser::paint_browser_section(
                cx,
                &self.theme,
                &self.snapshot,
                &edit_ctx,
                self.locale,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.image, "browser");
        if caps.image && self.snapshot.is_image_node {
            y = crate::widgets::property_panel_image_node::paint_image_node_section(
                cx,
                &self.theme,
                &self.snapshot,
                self.image_panel_view
                    .as_ref()
                    .and_then(|v| v.warning.as_ref()),
                self.locale,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.video, "image");
        if caps.image && self.snapshot.video.is_some() {
            y = crate::widgets::property_panel_video::paint_video_section(
                cx,
                &self.theme,
                &self.snapshot,
                &edit_ctx,
                self.locale,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.appearance, "video");
        if caps.opacity {
            y = crate::widgets::property_panel_appearance::paint(
                cx,
                &self.theme,
                &self.snapshot,
                &visible,
                &self.labels,
                &edit_ctx,
                self.locale,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.fill, "appearance");
        if caps.fill {
            y = sections::paint_fill_section(
                cx,
                &self.theme,
                &self.snapshot,
                &edit_ctx,
                &self.labels,
                visible,
                self.locale,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.stroke, "fill");
        if caps.stroke {
            y = crate::widgets::property_panel_stroke::paint_stroke_section(
                cx,
                &self.theme,
                &self.snapshot,
                &edit_ctx,
                &self.labels,
                self.stroke_variable_ref.as_deref(),
                visible.stroke_shows_variable(),
                x,
                y,
                w,
                self.stroke_edit_mode,
            );
        }
        y = section_start(y, tops.effects, "stroke");
        if caps.effects {
            y = sections::paint_effects_section(
                cx,
                &self.theme,
                &self.labels,
                &self.snapshot.effects,
                &edit_ctx,
                self.locale,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.interactions, "effects");
        if caps.interactions {
            y = sections::paint_interactions_section(
                cx,
                &self.theme,
                &self.snapshot.interactions,
                &edit_ctx,
                self.locale,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.export, "interactions");
        if caps.export {
            y = sections::paint_export_section(
                cx,
                &self.theme,
                &self.labels,
                self.export_format,
                self.export_scale,
                visible.export_scale_row,
                self.export_section_open,
                x,
                y,
                w,
            );
        }
        y = section_start(y, tops.code, "export");
        crate::widgets::property_panel_code_chips::paint_code_chips_section(
            cx,
            &self.theme,
            self.labels.tab_code,
            visible.code_open,
            self.codegen.framework,
            x,
            y,
            w,
        );
        // Base-action feedback belongs to the scrolling panel body. Paint it
        // before every floating menu so a stale hover/press wash can never be
        // composited over popup chrome. The menu-specific hover states below
        // then remain the sole feedback on the top-most surface.
        if self.action_hover.is_some() || self.action_pressed.is_some() {
            let rects = sections::action_button_rects_with_fill_picker(
                self.scrolled_rect(rect),
                self.visible_sections(),
                &self.snapshot.effects,
                &self.snapshot.fills,
                &self.snapshot.interactions,
                self.fill_type_picker.open,
                self.fill_type_picker_index,
                self.font_picker.open,
                self.font_weight_picker_open,
                self.export_scale_picker_open,
                self.export_format_picker_open,
                self.layout_align_popover_open,
            );
            if let Some(i) = self.action_hover {
                if let Some((action, r)) = rects.get(i) {
                    let wash = action_wash_rect(action, *r);
                    paint_button_feedback_wash(
                        cx.backend,
                        &self.theme,
                        wash,
                        6.0,
                        true,
                        self.action_pressed == Some(i),
                    );
                }
            }
            if let Some(i) = self.action_pressed {
                if self.action_hover != Some(i) {
                    if let Some((action, r)) = rects.get(i) {
                        let wash = action_wash_rect(action, *r);
                        paint_button_feedback_wash(cx.backend, &self.theme, wash, 6.0, false, true);
                    }
                }
            }
        }
        cx.backend.restore();
    }

    /// What hangs from the sections: the tooltip and the open menus. They
    /// may reach past a short card, down to the end of the panel's slot.
    pub fn paint_menus(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        let _density = self.density_scope();
        if self.page_only || matches!(self.tab, de_editor_core::PropertyTab::Code) {
            return;
        }
        let caps = self.capabilities();
        let (x, w) = (rect.origin.x, rect.size.x);
        let top = rect.origin.y + crate::widgets::property_panel_inputs::panel_header_height();
        cx.backend.save();
        cx.backend.clip_rect(Rect {
            origin: Point2D::new(x, top),
            size: Point2D::new(w, (rect.origin.y + rect.size.y - top).max(0.0)),
        });
        let scrolled = self.scrolled_rect(rect);
        let hovered = self.action_hover.and_then(|i| {
            let (action, at) = self.popup_action_rects(rect).into_iter().nth(i)?;
            Some((self.action_tooltip(&action)?, at))
        });
        if let Some((label, at)) = hovered {
            crate::widgets::property_panel_corner::paint_tooltip(cx, &self.theme, at, label);
        } else if let Some(index) = self.sections_open.cut_label_hover {
            cut_labels::paint_tooltip(cx, &self.theme, rect, index);
        }
        // Effects "+" add-menu overlay.
        if self.effect_add_picker_open {
            if let Some(add_rect) = self.effect_add_button_rect(scrolled) {
                crate::widgets::property_panel_effects::paint_effect_add_menu(
                    cx,
                    &self.theme,
                    &self.labels,
                    add_rect,
                    self.effect_add_menu_hover,
                );
            }
        }
        // The shared Interactions / Motion popover.
        if self.interaction_menu_open {
            if let Some(anchor) = self.interaction_menu_anchor_rect(scrolled) {
                let rows = self.interaction_menu_rows();
                crate::widgets::property_panel_interactions::paint_interaction_menu(
                    cx,
                    &self.theme,
                    anchor,
                    crate::widgets::property_panel_interactions::interaction_menu_viewport(rect),
                    &rows,
                    self.interaction_menu_hover,
                );
            }
        }
        // A fill row's `⋯` menu — under the fill-type / blend pickers
        // it opens, over everything else.
        if caps.fill {
            if let Some(index) = self.fill_menu_open {
                let button = self
                    .popup_action_rects(rect)
                    .into_iter()
                    .find_map(|(a, r)| {
                        matches!(a, PropertyPanelAction::ToggleFillMenu(i) if i == index)
                            .then_some(r)
                    });
                if let (Some(button), Some(fill)) = (button, self.snapshot.fills.get(index)) {
                    crate::widgets::property_panel_fill_menu::paint_fill_menu(
                        cx,
                        &self.theme,
                        self.locale,
                        fill,
                        index,
                        self.snapshot.fills.len(),
                        button,
                        rect.size.x,
                    );
                }
            }
        }
        // Fill-type picker overlay sits on top of everything below
        // the Fill section so it can extend past the section divider.
        if caps.fill && self.fill_type_picker.open {
            let fi = self.fill_type_picker_index;
            if let Some(action_rect) = sections::fill_type_toggle_action_rect(
                scrolled,
                self.visible_sections(),
                &self.snapshot.effects,
                &self.snapshot.fills,
                fi,
            ) {
                let active = self
                    .snapshot
                    .fills
                    .get(fi)
                    .map(|f| f.fill_type)
                    .unwrap_or(self.fill_type);
                sections::paint_fill_type_picker(
                    cx,
                    &self.theme,
                    action_rect,
                    crate::widgets::property_panel_fill::fill_type_picker_viewport(rect),
                    &self.fill_type_picker,
                    active,
                    self.locale,
                );
            }
        }
        if caps.text && self.font_picker.open {
            if let Some(text) = self.snapshot.text.as_ref() {
                let entries = self.font_picker_entries();
                crate::widgets::property_panel_typography::paint_font_picker(
                    cx,
                    &self.theme,
                    scrolled,
                    self.visible_sections(),
                    self.locale,
                    &entries,
                    self.font_import_supported,
                    &self.font_picker_search,
                    &self.font_picker,
                    self.font_picker_import_hover,
                    &text.font_family,
                    self.now_ms,
                );
            }
        }
        if caps.text && self.font_weight_picker_open {
            if let Some(text) = self.snapshot.text.as_ref() {
                crate::widgets::property_panel_text::paint_font_weight_picker(
                    cx,
                    &self.theme,
                    scrolled,
                    self.visible_sections(),
                    self.locale,
                    text.font_weight,
                    self.font_weight_picker_hover,
                    self.font_weight_picker_pressed,
                );
            }
        }
        // The Layout menu, over the sections below its button.
        if self.layout_align_popover_open {
            if let Some(menu) = self.layout_menu_rect(scrolled) {
                crate::widgets::property_panel_layout_menu::paint(
                    cx,
                    &self.theme,
                    self.locale,
                    &self.snapshot,
                    crate::widgets::property_panel_flex::LayoutShape::of(&self.visible_sections()),
                    self.layout_align_popover_hover,
                    menu,
                );
            }
        }
        if caps.stroke && self.stroke_mode_popover_open {
            crate::widgets::property_panel_stroke::paint_stroke_mode_popover(
                cx,
                &self.theme,
                self.locale,
                self.stroke_edit_mode,
                self.stroke_mode_popover_hover,
                x,
                self.section_tops(scrolled).stroke,
                w,
            );
        }
        // Export-section inline select popups — painted last so the
        // scale / format dropdown overlays sit above every section.
        if caps.export && (self.export_scale_picker_open || self.export_format_picker_open) {
            sections::paint_export_picker(
                cx,
                &self.theme,
                scrolled,
                self.visible_sections(),
                &self.snapshot.effects,
                &self.snapshot.fills,
                &self.snapshot.interactions,
                self.export_scale_picker_open,
                self.export_format_picker_open,
                self.export_scale,
                self.export_format,
                self.export_picker_hover,
            );
        }
        // The colour-variable picker paints as a floating popover over the
        // visible rail, so a long variable list scrolls inside its own
        // capped box instead of stretching the inspector.
        if let Some(layout) = self.color_variable_picker_layout_logical(rect) {
            crate::widgets::property_panel_color_variables::paint_color_variable_picker(
                cx,
                &self.theme,
                &layout,
                &self.color_variables,
                self.bound_color_variable_ref(),
                self.color_variable_picker_hover,
                self.locale,
            );
        }
        self.paint_compositing_picker(cx, rect);
        cx.backend.restore();
    }
}

impl PropertyPanel {
    /// Paint inspector overlays that are allowed to extend out of the
    /// right rail. Hosts call this late in their composition pass so
    /// the image-fill / search / generate popovers sit above floating
    /// canvas controls.
    pub fn paint_overlays(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        let _density = self.density_scope();
        if self.page_only {
            return;
        }
        let caps = self.capabilities();
        if !(caps.fill || caps.image) {
            return;
        }
        // The Code tab paints no Design sections — none of the
        // Design-anchored popovers may float over it.
        if matches!(self.tab, de_editor_core::PropertyTab::Code) {
            return;
        }
        let scroll = self.effective_scroll(rect);
        let scrolled = Rect {
            origin: Point2D::new(rect.origin.x, rect.origin.y - scroll),
            size: rect.size,
        };
        if self.image_fill_popover_open {
            let edit_ctx = sections::EditContext {
                focus: self.focus,
                draft: self.draft.as_str(),
                input: &self.input,
                caret: self.caret_pos,
                select_all: self.select_all,
                now_ms: self.now_ms,
            };
            sections::paint_image_fill_popover(
                cx,
                &self.theme,
                scrolled,
                self.visible_sections(),
                &self.snapshot,
                &edit_ctx,
                self.locale,
            );
        }
        if caps.image && self.image_panel.search_open {
            crate::widgets::property_panel_image_popovers::paint_search_popover(
                cx,
                &self.theme,
                scrolled,
                self.visible_sections(),
                &self.image_panel,
                self.locale,
                self.now_ms,
            );
        }
        if caps.image && self.image_panel.generate_open {
            crate::widgets::property_panel_image_popovers::paint_generate_popover(
                cx,
                &self.theme,
                scrolled,
                self.visible_sections(),
                &self.image_panel,
                self.image_gen_profile.as_ref(),
                self.locale,
                self.now_ms,
            );
        }
    }
}

/// Paint resumes each section at its shared top. In debug builds, check
/// that the section above (`above`) ended exactly there, so a paint
/// routine whose height drifts from `section_tops` fails every panel
/// paint test instead of silently misaligning hit targets.
fn section_start(painted_end: f32, top: f32, above: &str) -> f32 {
    debug_assert!(
        (painted_end - top).abs() < 0.5,
        "{above} section painted to {painted_end}, but the next section starts at {top}"
    );
    top
}
