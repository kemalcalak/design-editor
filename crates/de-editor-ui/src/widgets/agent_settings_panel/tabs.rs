//! The sidebar: its title, one row per page, and the version with the
//! update state at the foot.

use super::*;
use crate::widgets::agent_settings_panel_geometry::nav_item_rect;
use crate::widgets::agent_settings_rows::{fit_text_weighted, paint_run};
use jian_widgets::centered_text_baseline_y;

const TITLE_FONT: f32 = 15.0;
const LABEL_FONT: f32 = 13.0;
const ICON: f32 = 15.0;
const ROW_PAD: f32 = 10.0;
const ICON_GAP: f32 = 9.0;
/// Below the last page, the version needs this much of the sidebar.
const FOOT_H: f32 = 50.0;

fn tab_icon(tab: AgentSettingsTab) -> Icon {
    match tab {
        AgentSettingsTab::General => Icon::Settings,
        AgentSettingsTab::Agents => Icon::Sparkles,
        AgentSettingsTab::Mcp => Icon::Plug,
        AgentSettingsTab::Images => Icon::Image,
        AgentSettingsTab::Fonts => Icon::Type,
        AgentSettingsTab::Shortcuts => Icon::Keyboard,
    }
}

impl AgentSettingsPanel<'_> {
    pub(super) fn paint_sidebar(&self, cx: &mut PaintCx<'_>, layout: AgentSettingsLayout) {
        let theme = &self.theme;
        let panel = layout.surface;
        cx.backend.fill_rect(
            Rect::xywh(panel.origin.x + NAV_W, panel.origin.y, 1.0, panel.size.y),
            theme.border,
        );
        let title = fit_text_weighted(
            cx,
            t_settings(self.ui, "settings.title"),
            NAV_W - 40.0,
            TITLE_FONT,
            700,
        );
        paint_run(
            cx,
            &title,
            TITLE_FONT,
            700,
            theme.foreground,
            Point2D::new(layout.header.origin.x + 20.0, layout.header.origin.y + 34.0),
        );
        for (i, tab) in self.navigation_tabs().iter().enumerate() {
            self.paint_nav_row(cx, nav_item_rect(panel, i), *tab);
        }
        self.paint_foot(cx, layout);
    }

    fn paint_nav_row(&self, cx: &mut PaintCx<'_>, row: Rect, tab: AgentSettingsTab) {
        let theme = &self.theme;
        let selected = tab == self.active_tab();
        if selected {
            cx.backend.fill_round_rect(row, 8.0, theme.muted);
        } else if self.settings.hover_nav == Some(tab) {
            cx.backend.fill_round_rect(row, 8.0, theme.button_hover);
        }
        let ink = if selected {
            theme.foreground
        } else {
            theme.muted_foreground
        };
        draw_icon(
            cx.backend,
            tab_icon(tab),
            Point2D::new(
                row.origin.x + ROW_PAD,
                row.origin.y + (row.size.y - ICON) / 2.0,
            ),
            ICON,
            ink,
            1.7,
        );
        let x = row.origin.x + ROW_PAD + ICON + ICON_GAP;
        let budget = (row.origin.x + row.size.x - ROW_PAD - x).max(0.0);
        let weight = if selected { 700 } else { 500 };
        let label = fit_text_weighted(cx, tab_i18n_label(self.ui, tab), budget, LABEL_FONT, weight);
        paint_run(
            cx,
            &label,
            LABEL_FONT,
            weight,
            ink,
            Point2D::new(x, centered_text_baseline_y(row, LABEL_FONT)),
        );
    }

    /// The version and what the update check last said. Left out where a
    /// host shows a single page, or the rows would run into it.
    fn paint_foot(&self, cx: &mut PaintCx<'_>, layout: AgentSettingsLayout) {
        let panel = layout.surface;
        let bottom = panel.origin.y + panel.size.y;
        let nav_end = layout.navigation.origin.y + layout.navigation.size.y;
        if self.mode == AgentSettingsPanelMode::McpOnly || bottom - nav_end < FOOT_H {
            return;
        }
        let x = panel.origin.x + 20.0;
        let budget = NAV_W - 40.0;
        let version = concat!("Design Editor ", env!("CARGO_PKG_VERSION"));
        let version = fit_text_weighted(cx, version, budget, 12.0, 600);
        paint_run(
            cx,
            &version,
            12.0,
            600,
            self.theme.muted_foreground,
            Point2D::new(x, bottom - 38.0),
        );
        if !agent_settings_general::AUTO_UPDATE_AVAILABLE {
            return;
        }
        let status = agent_settings_general::update_status_text(self.ui);
        let status = fit_text_weighted(cx, &status, budget, 12.0, 500);
        paint_run(
            cx,
            &status,
            12.0,
            500,
            self.theme.muted_subtle,
            Point2D::new(x, bottom - 21.0),
        );
    }
}
