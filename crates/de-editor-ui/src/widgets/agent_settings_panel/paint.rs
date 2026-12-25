//! Paint pass for [`AgentSettingsPanel`]: the window, the page title, the
//! close button and the active page, plus the `Widget` impl. The sidebar is
//! in the `tabs` sibling.

use super::*;
use crate::widgets::agent_settings_controls::paint_icon_button;
use crate::widgets::agent_settings_panel_geometry::page_title_rect;
use crate::widgets::agent_settings_rows::{fit_text_weighted, paint_run};

const PAGE_TITLE_FONT: f32 = 17.0;

impl Widget for AgentSettingsPanel<'_> {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn layout(&self, _cx: &crate::widgets::LayoutCx) -> crate::widgets::LayoutBox {
        let m = self.ui.chrome_density.metrics();
        crate::widgets::LayoutBox {
            rect: Rect::xywh(0.0, 0.0, m.settings_width, m.settings_height),
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, rect: Rect) {
        let _density = self.density();
        let layout = self.resolved_layout(rect);
        let theme = &self.theme;
        cx.backend.fill_round_rect(rect, PANEL_RADIUS, theme.card);
        self.paint_sidebar(cx, layout);
        cx.backend
            .stroke_round_rect(rect, PANEL_RADIUS, theme.border, 1.0);
        self.paint_page_title(cx, rect);
        let scroll = self.effective_scroll(rect);
        cx.backend.save();
        cx.backend.clip_rect(layout.content_paint_clip());
        cx.backend.translate(Point2D::new(0.0, -scroll));
        self.paint_page(cx, layout.content);
        cx.backend.restore();
        self.paint_page_menus(cx, rect, scroll);
        paint_icon_button(
            cx,
            theme,
            layout.close_target,
            Icon::Close,
            theme.muted_foreground,
            self.settings.hover_agent_settings_close,
            self.ui
                .button_pressed(ButtonPressTarget::AgentSettings(AgentSettingsButton::Close)),
        );
    }

    fn access_node(&self) -> accesskit::Node {
        let mut node = accesskit::Node::new(accesskit::Role::Dialog);
        node.set_label("Settings");
        node
    }
}

impl AgentSettingsPanel<'_> {
    fn paint_page_title(&self, cx: &mut PaintCx<'_>, panel: Rect) {
        let rect = page_title_rect(panel);
        let title = tab_i18n_label(self.ui, self.active_tab());
        let title = fit_text_weighted(cx, title, rect.size.x, PAGE_TITLE_FONT, 700);
        paint_run(
            cx,
            &title,
            PAGE_TITLE_FONT,
            700,
            self.theme.foreground,
            Point2D::new(
                rect.origin.x,
                jian_widgets::centered_text_baseline_y(rect, PAGE_TITLE_FONT),
            ),
        );
    }

    fn paint_page(&self, cx: &mut PaintCx<'_>, content: Rect) {
        let (theme, settings, ui, now_ms) = (&self.theme, &self.settings, self.ui, self.now_ms);
        match self.active_tab() {
            AgentSettingsTab::General => {
                agent_settings_general::paint_general_tab(cx, theme, settings, ui, content, now_ms)
            }
            AgentSettingsTab::Agents => {
                self.agents_tab()
                    .paint(cx, theme, super::hit_test::agents_body(content), now_ms)
            }
            AgentSettingsTab::Mcp => {
                agent_settings_mcp::paint_mcp_tab(cx, theme, settings, ui, content, now_ms)
            }
            AgentSettingsTab::Images => {
                agent_settings_images::paint_images_tab(cx, theme, settings, ui, content, now_ms)
            }
            AgentSettingsTab::Fonts => {
                agent_settings_fonts::paint_fonts_tab(cx, theme, ui, content)
            }
            AgentSettingsTab::Shortcuts => {
                agent_settings_shortcuts::paint_shortcuts_tab(cx, theme, ui, content)
            }
        }
    }

    /// Menus that stand over the page: they escape the body's clip.
    fn paint_page_menus(&self, cx: &mut PaintCx<'_>, panel: Rect, scroll: f32) {
        let content = self.resolved_content_viewport(panel);
        match self.active_tab() {
            AgentSettingsTab::Fonts => agent_settings_fonts::paint_picker(
                cx,
                &self.theme,
                panel,
                content,
                self.ui,
                scroll,
                self.now_ms,
            ),
            AgentSettingsTab::General => {
                agent_settings_general::paint_language_menu(cx, self.ui, panel, content, scroll)
            }
            AgentSettingsTab::Mcp => crate::widgets::agent_settings_mcp_servers::paint_add_menu(
                cx,
                &self.theme,
                self.ui,
                panel,
                content,
                scroll,
            ),
            _ => {}
        }
    }
}
