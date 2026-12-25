//! Title row of [`super::ai_chat_panel::AIChatPlaceholder`]: the open
//! chat's name, "Earlier chats" and "New chat", plus the maximize glyph
//! between them while the chat floats. The name and the history button are
//! one target that opens `ai_chat_session_menu`, the list of this file's
//! chats.
//!
//! [`header_layout`] is the single rect source paint and hit-test read.

use crate::widgets::ai_chat_chrome::{chat_label, icon_button, label_baseline};
use crate::widgets::chrome_density::metrics;
use crate::widgets::home_surface::HomePalette;
use crate::widgets::icons::Icon;
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::text_metrics::CHROME_FONT_FAMILY;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};
use de_editor_core::ChatHeaderButton;

/// From the last button to the panel's right edge.
const RIGHT_INSET: f32 = 6.0;
const BUTTON_GAP: f32 = 2.0;
const HISTORY_ICON: f32 = 14.0;
const PLUS_ICON: f32 = 15.0;
const TITLE_WEIGHT: u16 = 700;
const SPINNER_D: f32 = 10.0;

/// Where the title row's controls sit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HeaderLayout {
    /// The name and [`history`](Self::history) together: opens the list.
    pub(crate) select: Rect,
    pub(crate) history: Rect,
    pub(crate) new_chat: Rect,
    /// The maximize glyph; `None` when the chat is pinned into a column,
    /// which has no window to maximize.
    pub(crate) maximize: Option<Rect>,
}

/// Lay the title row out inside the panel `rect`, in the density in effect.
pub(crate) fn header_layout(rect: Rect, pinned: bool) -> HeaderLayout {
    let side = metrics().chat_header_button;
    let y = rect.origin.y + (metrics().chat_header_height - side) / 2.0;
    let mut right = rect.origin.x + rect.size.x - RIGHT_INSET;
    let mut button = || {
        let r = Rect::xywh(right - side, y, side, side);
        right = r.origin.x - BUTTON_GAP;
        r
    };
    let new_chat = button();
    let maximize = (!pinned).then(&mut button);
    let history = button();
    let left = rect.origin.x + RIGHT_INSET;
    let select_right = history.origin.x + side;
    HeaderLayout {
        select: Rect::xywh(left, y, (select_right - left).max(side), side),
        history,
        new_chat,
        maximize,
    }
}

/// What the title row paints for one frame.
pub(crate) struct SessionHeader<'a> {
    pub(crate) title: &'a str,
    pub(crate) menu_open: bool,
    pub(crate) running: bool,
    pub(crate) maximize_icon: Icon,
    pub(crate) hover: Option<ChatHeaderButton>,
    pub(crate) pressed: Option<ChatHeaderButton>,
    pub(crate) now_ms: u64,
}

pub(crate) fn paint_session_header(
    cx: &mut PaintCx<'_>,
    palette: &HomePalette,
    rect: Rect,
    layout: &HeaderLayout,
    header: &SessionHeader<'_>,
) {
    let active = |button| header.hover == Some(button) || header.pressed == Some(button);
    let mut text_right = layout.history.origin.x - 6.0;
    if header.running {
        let centre = Point2D::new(
            text_right - SPINNER_D / 2.0,
            layout.history.origin.y + layout.history.size.y / 2.0,
        );
        paint_spinner(cx, palette, centre, header.now_ms);
        text_right -= SPINNER_D + 6.0;
    }
    let size = metrics().chat_title_size;
    let title_x = rect.origin.x + metrics().chat_title_pad;
    let title = LabelWidths::measuring(&mut *cx.backend).fit(
        header.title,
        (text_right - title_x).max(0.0),
        size,
        CHROME_FONT_FAMILY,
        TITLE_WEIGHT,
    );
    chat_label(
        cx,
        &title,
        size,
        palette.text,
        TITLE_WEIGHT,
        Point2D::new(title_x, label_baseline(layout.select, size)),
    );

    let open = header.menu_open || active(ChatHeaderButton::SessionMenu);
    icon_button(
        cx,
        palette,
        layout.history,
        Icon::History,
        HISTORY_ICON,
        open,
    );
    if let Some(maximize) = layout.maximize {
        let active = active(ChatHeaderButton::ToggleMaximize);
        icon_button(
            cx,
            palette,
            maximize,
            header.maximize_icon,
            HISTORY_ICON,
            active,
        );
    }
    let active = active(ChatHeaderButton::NewChat);
    icon_button(cx, palette, layout.new_chat, Icon::Plus, PLUS_ICON, active);
}

/// A small rotating arc: the session's agent is running.
pub(crate) fn paint_spinner(
    cx: &mut PaintCx<'_>,
    palette: &HomePalette,
    centre: Point2D,
    now_ms: u64,
) {
    let r = SPINNER_D / 2.0;
    let angle = (now_ms % 1000) as f32 / 1000.0 * std::f32::consts::TAU;
    cx.backend.stroke_oval(
        Rect::xywh(centre.x - r, centre.y - r, SPINNER_D, SPINNER_D),
        palette.border,
        1.4,
    );
    cx.backend.stroke_line(
        centre,
        Point2D::new(centre.x + angle.cos() * r, centre.y + angle.sin() * r),
        palette.accent,
        1.5,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::chrome_density::enter;
    use de_editor_core::chrome_metrics::ChromeDensity;

    fn rail() -> Rect {
        Rect::xywh(12.0, 90.0, 288.0, 700.0)
    }

    #[test]
    fn the_name_and_history_are_one_target_beside_new_chat() {
        for density in ChromeDensity::ALL {
            let _density = enter(density);
            let l = header_layout(rail(), true);
            assert!(l.maximize.is_none());
            assert!(l.select.contains(l.history.origin + l.history.size * 0.5));
            assert!(l.select.origin.x + l.select.size.x <= l.new_chat.origin.x);
            assert_eq!(l.new_chat.origin.x + l.new_chat.size.x, 300.0 - RIGHT_INSET);
            let bottom = l.select.origin.y + l.select.size.y;
            assert!(l.select.origin.y >= 90.0);
            assert!(bottom <= 90.0 + metrics().chat_header_height);
        }
    }

    #[test]
    fn a_floating_chat_puts_maximize_between_history_and_new_chat() {
        let l = header_layout(rail(), false);
        let m = l.maximize.expect("floating chats can maximize");
        assert!(l.select.origin.x + l.select.size.x <= m.origin.x);
        assert!(m.origin.x + m.size.x <= l.new_chat.origin.x);
    }
}
