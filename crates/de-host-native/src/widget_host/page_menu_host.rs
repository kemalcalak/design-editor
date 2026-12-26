//! The file pill's page list (#402): thin arms over the shared
//! `de_editor_ui::widgets::page_menu` flow.

use de_editor_ui::widgets::page_menu::{self, PageMenuPress};
use de_editor_ui::widgets::PaintCx;
use de_editor_ui::Point2D;

use super::WidgetHostNative;
use crate::backend::NativeFrameBackend;

impl WidgetHostNative {
    /// Whether the open list took the press; one off the list closes it.
    pub(in crate::widget_host) fn press_page_menu(
        &mut self,
        x: f32,
        y: f32,
        viewport_w: f32,
        viewport_h: f32,
    ) -> bool {
        let point = Point2D::new(x, y);
        let Some(outcome) = page_menu::press(&mut self.editor_state, viewport_w, viewport_h, point)
        else {
            return false;
        };
        match outcome {
            PageMenuPress::Switched => self.fit_active_page_after_switch(viewport_w, viewport_h),
            PageMenuPress::Consumed => {}
            PageMenuPress::Outside => {
                self.blur_text_inputs_on_blank_press();
            }
        }
        self.mark_dirty();
        true
    }

    pub(in crate::widget_host) fn update_page_menu_hover(&mut self, x: f32, y: f32) -> bool {
        let (w, h) = (self.last_viewport_w, self.last_viewport_h);
        let changed = page_menu::hover(&mut self.editor_state, w, h, Point2D::new(x, y));
        if changed == Some(true) {
            self.mark_dirty();
            return true;
        }
        false
    }

    pub(in crate::widget_host) fn try_scroll_page_menu(
        &mut self,
        x: f32,
        y: f32,
        delta_y: f32,
        viewport_w: f32,
        viewport_h: f32,
    ) -> bool {
        let point = Point2D::new(x, y);
        let state = &mut self.editor_state;
        let Some(moved) = page_menu::scroll(state, viewport_w, viewport_h, point, delta_y) else {
            return false;
        };
        if moved {
            self.mark_dirty();
        }
        true
    }

    pub(in crate::widget_host) fn paint_page_menu(
        &self,
        frame: &mut NativeFrameBackend<'_>,
        viewport_w: f32,
        viewport_h: f32,
    ) {
        if let Some(rect) = page_menu::open_rect(&self.editor_state, viewport_w, viewport_h) {
            let mut cx = PaintCx {
                backend: &mut *frame,
            };
            page_menu::PageMenu::for_editor(&self.editor_state).paint(&mut cx, rect);
        }
    }
}
