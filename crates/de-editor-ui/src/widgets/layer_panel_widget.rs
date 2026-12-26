//! [`LayerPanel`]'s paint pass: the page list over the layer tree (#402).
//! Every rect comes from `layer_panel_metrics` and `LayerPanel::regions`,
//! which the hit-test reads too.

use super::layer_panel::{DropPosition, DropTarget, LayerItem, LayerPanel, PageItem};
use super::layer_panel_metrics::{
    collapse_target, delete_page_target, glyph_rect_in, layer_action_targets, layer_indent,
    layer_label_x, layer_node_icon,
};
use super::layer_panel_paint::{
    layer_content_clip, layer_label_room, paint_drag_ghost, paint_rename_input, paint_row_label,
    paint_run, paint_section_header, RowLabel, PAGE_WEIGHT_ACTIVE, ROW_WEIGHT, ROW_WEIGHT_SELECTED,
};
use super::layer_panel_walkers::{visible_row_range, LayerRegions};
use crate::widgets::icons::{draw_icon, Icon};
use crate::widgets::text_metrics::measure_chrome;
use crate::widgets::{LayoutBox, LayoutCx, PaintCx, Widget, WidgetId};
use crate::{Color, Point2D, Rect};

/// Icon and name of a hidden layer, against a shown one's.
const HIDDEN_ALPHA: f32 = 0.6;
/// Between a page's name and its count.
const COUNT_GAP: f32 = 8.0;

impl Widget for LayerPanel {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn layout(&self, cx: &LayoutCx) -> LayoutBox {
        LayoutBox {
            rect: Rect::xywh(0.0, 0.0, cx.available_width, self.intrinsic_height()),
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        cx.backend.fill_rect(rect, self.theme.card);
        let r = self.regions(rect);
        let m = self.metrics;
        let header = |cx: &mut PaintCx<'_>, y, label, icon| {
            paint_section_header(cx, &self.theme, rect, y, label, icon, m);
        };
        header(cx, r.pages_header_y, self.pages_label, Icon::Plus);
        self.paint_pages(cx, rect, &r);
        // The hairline between the two sections.
        cx.backend.fill_rect(
            Rect::xywh(
                rect.origin.x,
                r.layers_header_y - m.section_gap / 2.0,
                rect.size.x,
                1.0,
            ),
            self.theme.border,
        );
        header(cx, r.layers_header_y, self.layers_label, Icon::Search);
        self.paint_layers(cx, rect, &r);
        if let Some((ghost, cursor_y)) = &self.drag_ghost {
            paint_drag_ghost(cx, &self.theme, ghost, *cursor_y, rect, m);
        }
    }

    fn access_node(&self) -> accesskit::Node {
        let mut node = accesskit::Node::new(accesskit::Role::Tree);
        node.set_label("Layers");
        node
    }
}

impl LayerPanel {
    /// Page rows, clipped and scrolled inside their bounded viewport.
    fn paint_pages(&self, cx: &mut PaintCx<'_>, rect: Rect, r: &LayerRegions) {
        let h = self.metrics.page_row_height;
        cx.backend.save();
        cx.backend.clip_rect(Rect::xywh(
            rect.origin.x,
            r.pages_rows_top,
            rect.size.x,
            r.pages_view_h,
        ));
        for index in visible_row_range(self.pages.len(), r.pages.offset, r.pages_view_h, h) {
            let y = r.pages_rows_top - r.pages.offset + index as f32 * h;
            let row = self.metrics.row_rect(rect, y, h);
            self.paint_page_row(cx, &self.pages[index], row);
        }
        cx.backend.restore();
    }

    fn paint_page_row(&self, cx: &mut PaintCx<'_>, page: &PageItem, row: Rect) {
        let m = self.metrics;
        if page.active || self.is_page_hovered(page.page_index) {
            let fill = if page.active {
                self.theme.muted
            } else {
                self.theme.button_hover
            };
            cx.backend.fill_round_rect(row, m.row_radius, fill);
        }
        let label_x = row.origin.x + m.row_pad_x;
        let count_w = measure_chrome(cx.backend, &page.count, m.count_font);
        let count_x = row.origin.x + row.size.x - m.row_pad_x - count_w;
        if let (true, Some(input)) = (page.renaming, self.rename_input.as_ref()) {
            let room = (count_x - COUNT_GAP - label_x).max(40.0);
            paint_rename_input(cx, &self.theme, input, row, (label_x, room), self.now_ms, m);
            return;
        }
        let (weight, color) = if page.active {
            (PAGE_WEIGHT_ACTIVE, self.theme.foreground)
        } else {
            (ROW_WEIGHT, self.theme.muted_foreground)
        };
        // The delete button takes the count's place under the pointer.
        let delete = self
            .page_delete_shown(page)
            .then(|| delete_page_target(row, m));
        let right = delete.map_or(count_x, |target| target.origin.x.min(count_x));
        paint_row_label(
            cx,
            &page.label,
            row,
            label_x,
            (right - COUNT_GAP - label_x).max(0.0),
            RowLabel {
                size: m.row_font,
                weight,
                color,
            },
        );
        if let Some(target) = delete {
            draw_icon(
                cx.backend,
                Icon::Close,
                glyph_rect_in(target, m.icon_size).origin,
                m.icon_size,
                self.theme.muted_foreground,
                1.4,
            );
        } else {
            let quiet = RowLabel {
                size: m.count_font,
                weight: 400,
                color: self.colors.quiet,
            };
            paint_run(cx, &page.count, row, count_x, quiet);
        }
    }

    /// Layer rows, clipped and scrolled inside their bounded viewport; only
    /// the rows on screen are visited.
    fn paint_layers(&self, cx: &mut PaintCx<'_>, rect: Rect, r: &LayerRegions) {
        cx.backend.save();
        cx.backend.clip_rect(Rect::xywh(
            rect.origin.x,
            r.layers_rows_top,
            rect.size.x,
            r.layers_view_h,
        ));
        for index in visible_row_range(
            self.items.len(),
            r.layers.offset,
            r.layers_view_h,
            self.metrics.layer_row_height,
        ) {
            let row = self.layer_row_rect(rect, r, index);
            self.paint_layer_row(cx, &self.items[index], row, r.layers.horizontal_offset);
        }
        // After the rows, so it sits on top of them.
        if let Some(drop) = &self.drop_target {
            self.paint_drop_target(cx, drop, rect);
        }
        cx.backend.restore();
    }

    fn paint_layer_row(&self, cx: &mut PaintCx<'_>, item: &LayerItem, row: Rect, offset: f32) {
        let m = self.metrics;
        // Live styling overlay, never baked into the cached item.
        let selected = self.is_row_selected(&item.node_id);
        if selected || self.is_row_hovered(&item.node_id) {
            let fill = if selected {
                self.colors.selected
            } else {
                self.theme.button_hover
            };
            cx.backend.fill_round_rect(row, m.row_radius, fill);
        }
        let shade = |color: Color| match item.hidden {
            true => color.with_alpha(color.a * HIDDEN_ALPHA),
            false => color,
        };
        // A component keeps its colour when selected: the row's ground
        // already says it is.
        let (icon_ink, name_ink) = if item.is_reusable || item.is_instance {
            (shade(self.colors.component), shade(self.colors.component))
        } else if item.hidden {
            (shade(self.theme.muted_foreground), self.colors.quiet)
        } else {
            (self.theme.muted_foreground, self.theme.foreground)
        };
        let actions = self.row_actions(item);
        let indent = layer_indent(item.depth, row.size.x, m);
        cx.backend.save();
        cx.backend.clip_rect(layer_content_clip(row, actions, m));
        cx.backend.translate(Point2D::new(-offset, 0.0));
        if item.has_children {
            let icon = if item.collapsed {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            };
            let glyph = glyph_rect_in(collapse_target(row, indent, 0.0, m), m.chevron_size);
            draw_icon(
                cx.backend,
                icon,
                glyph.origin,
                m.chevron_size,
                shade(self.colors.quiet),
                1.6,
            );
        }
        draw_icon(
            cx.backend,
            item.icon,
            layer_node_icon(row, indent, m),
            m.icon_size,
            icon_ink,
            1.4,
        );
        let label_x = layer_label_x(row, indent, m);
        let room = layer_label_room(row, label_x, offset, actions, m);
        if let (true, Some(input)) = (item.renaming, self.rename_input.as_ref()) {
            let span = (label_x, room - 2.0);
            paint_rename_input(cx, &self.theme, input, row, span, self.now_ms, m);
        } else {
            let style = RowLabel {
                size: m.row_font,
                weight: if selected {
                    ROW_WEIGHT_SELECTED
                } else {
                    ROW_WEIGHT
                },
                color: name_ink,
            };
            paint_row_label(cx, &item.label, row, label_x, room, style);
        }
        cx.backend.restore();
        self.paint_row_actions(cx, item, row, actions);
    }

    fn paint_row_actions(
        &self,
        cx: &mut PaintCx<'_>,
        item: &LayerItem,
        row: Rect,
        (eye, lock): (bool, bool),
    ) {
        let m = self.metrics;
        let (eye_slot, lock_slot) = layer_action_targets(row, m);
        let mut icon = |shown: bool, icon: Icon, slot: Rect, size: f32| {
            if shown {
                let at = glyph_rect_in(slot, size).origin;
                draw_icon(cx.backend, icon, at, size, self.theme.muted_foreground, 1.4);
            }
        };
        let eye_icon = if item.hidden { Icon::EyeOff } else { Icon::Eye };
        let lock_icon = if item.locked {
            Icon::Lock
        } else {
            Icon::LockOpen
        };
        icon(eye, eye_icon, eye_slot, m.eye_size);
        icon(lock, lock_icon, lock_slot, m.lock_size);
    }

    /// Before / After: a line between two rows. Into: an outline around the
    /// container the drop goes into.
    fn paint_drop_target(&self, cx: &mut PaintCx<'_>, drop: &DropTarget, rect: Rect) {
        let m = self.metrics;
        match drop.position {
            DropPosition::Before | DropPosition::After => cx.backend.fill_rect(
                Rect::xywh(
                    rect.origin.x + m.row_pad_x,
                    drop.indicator_y - 1.0,
                    rect.size.x - m.row_pad_x * 2.0,
                    2.0,
                ),
                self.theme.primary,
            ),
            DropPosition::Into => cx.backend.stroke_round_rect(
                m.row_rect(rect, drop.indicator_y, m.layer_row_height),
                m.row_radius,
                self.theme.primary,
                1.5,
            ),
        }
    }
}
