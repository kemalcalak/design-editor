use crate::theme::Theme;
use crate::widgets::button::tokens_from_theme;
use crate::widgets::PaintCx;
use crate::{Color, Rect};
use jian_widgets::components::switch::Switch;

pub(super) const SETTINGS_SWITCH_W: f32 = 30.0;
pub(super) const SETTINGS_SWITCH_H: f32 = 18.0;

/// The track of a switch that is off: 3:1 or better against the window, so
/// an off switch still reads as a control.
fn off_track(theme: &Theme) -> Color {
    let grey = |v: u8| f32::from(v) / 255.0;
    let (r, g, b) = if theme.card.r > 0.5 {
        (0x85, 0x89, 0x95)
    } else {
        (0x62, 0x65, 0x71)
    };
    Color {
        r: grey(r),
        g: grey(g),
        b: grey(b),
        a: 1.0,
    }
}

/// Paint a settings switch: accent when on, grey when off, white knob.
/// `on` is the setting; the control itself is always live.
pub(super) fn paint_settings_switch(cx: &mut PaintCx<'_>, theme: &Theme, rect: Rect, on: bool) {
    let mut tokens = tokens_from_theme(theme);
    tokens.input = off_track(theme);
    Switch {
        on,
        enabled: true,
        hovered: false,
        pressed: false,
    }
    .paint(cx.backend, rect, &tokens);
}
