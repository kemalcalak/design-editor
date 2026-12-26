//! Home v2 design tokens (issue #22). Home keeps its own palette instead
//! of the editor chrome theme so the approved frames' light/dark values
//! stay testable without a renderer.
//!
//! The values are the #402 boards', except where the board's own text would
//! fall under 4.5:1: white on the dark accent, and the light theme's quiet
//! text and success green, are a few steps darker here.

use crate::theme::Theme;
use crate::Color;
use de_editor_core::ThemeMode;

/// UI face for every Home label: the chrome face, named once (#441).
pub(crate) const SANS: &str = crate::widgets::text_metrics::CHROME_FONT_FAMILY;
/// Mono face for the MCP endpoint, snippets and file folders.
pub(crate) const MONO: &str = "JetBrains Mono";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HomePalette {
    /// Page background.
    pub bg: Color,
    /// Sidebar, cards, popovers.
    pub surface: Color,
    /// Selected / hovered rows and chips.
    pub subtle: Color,
    /// Translucent hover wash for buttons whose feedback paints over
    /// their icon: `text` at an alpha that lands within ~3/255 of `subtle`
    /// over `surface`.
    pub hover: Color,
    pub border: Color,
    pub text: Color,
    pub text_2: Color,
    pub text_3: Color,
    pub accent: Color,
    pub on_accent: Color,
    /// The canvas selection, named as a chip (#402): ink and ground.
    pub selection: Color,
    pub selection_wash: Color,
    /// The same chip for a component or an instance.
    pub component: Color,
    pub component_wash: Color,
    /// Success: the MCP running dot and "connected" labels.
    pub ok: Color,
    /// Something needs a look, but nothing is lost.
    pub warn: Color,
    /// Popover drop shadow.
    pub shadow: Color,
}

impl HomePalette {
    pub const fn dark() -> Self {
        Self {
            bg: hex(0x14, 0x15, 0x19),
            surface: hex(0x1B, 0x1C, 0x21),
            subtle: hex(0x25, 0x26, 0x2D),
            hover: hex_alpha(0xED, 0xED, 0xF0, 0.05),
            border: hex(0x2B, 0x2D, 0x34),
            text: hex(0xED, 0xED, 0xF0),
            text_2: hex(0xA3, 0xA5, 0xAF),
            text_3: hex(0x8B, 0x8E, 0x99),
            accent: hex(0x3D, 0x6C, 0xF3),
            on_accent: Color::WHITE,
            selection: hex(0xA9, 0xBE, 0xFF),
            selection_wash: hex(0x22, 0x2B, 0x47),
            component: hex(0xB3, 0xA2, 0xFF),
            component_wash: hex(0x2A, 0x26, 0x40),
            ok: hex(0x3D, 0xBE, 0x84),
            warn: hex(0xE5, 0xA9, 0x3C),
            shadow: Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.36,
            },
        }
    }

    pub const fn light() -> Self {
        Self {
            bg: hex(0xEC, 0xED, 0xF1),
            surface: hex(0xFC, 0xFC, 0xFD),
            subtle: hex(0xEE, 0xEF, 0xF2),
            hover: hex_alpha(0x17, 0x18, 0x1C, 0.06),
            border: hex(0xE0, 0xE1, 0xE7),
            text: hex(0x17, 0x18, 0x1C),
            text_2: hex(0x5C, 0x5F, 0x69),
            text_3: hex(0x67, 0x6A, 0x75),
            accent: hex(0x2F, 0x5B, 0xE0),
            on_accent: Color::WHITE,
            selection: hex(0x23, 0x48, 0xB8),
            selection_wash: hex(0xE6, 0xEC, 0xFD),
            component: hex(0x5B, 0x3F, 0xC4),
            component_wash: hex(0xEF, 0xEB, 0xFC),
            ok: hex(0x1A, 0x7A, 0x50),
            warn: hex(0x8A, 0x5A, 0x00),
            shadow: Color {
                r: 0.09,
                g: 0.102,
                b: 0.12,
                a: 0.13,
            },
        }
    }

    /// Text and small glyphs in the accent's colour: links. The accent
    /// itself is a fill; as text it is too dim on the dark surfaces.
    pub fn accent_ink(&self) -> Color {
        self.selection
    }

    /// The segment on show in a `subtle` track.
    pub fn segment(&self) -> Color {
        if self.bg.r > 0.5 {
            Color::WHITE
        } else {
            hex(0x33, 0x35, 0x3E)
        }
    }

    /// The ground of Home's own controls (kind chips, New file, thumbnails,
    /// the sidebar's selected row): a step deeper than `subtle`, which
    /// hardly shows on the light page.
    pub fn control(&self) -> Color {
        if self.bg.r > 0.5 {
            hex(0xDF, 0xE1, 0xE8)
        } else {
            self.subtle
        }
    }

    /// The palette `theme` was made from, for a widget that carries only the
    /// theme.
    pub(crate) fn of_theme(theme: &Theme) -> Self {
        if theme.background.r > 0.5 {
            Self::light()
        } else {
            Self::dark()
        }
    }

    pub const fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
        }
    }
}

const fn hex(r: u8, g: u8, b: u8) -> Color {
    hex_alpha(r, g, b, 1.0)
}

const fn hex_alpha(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

/// `color` at `factor` of its alpha.
pub(crate) fn fade(color: Color, factor: f32) -> Color {
    Color {
        a: color.a * factor,
        ..color
    }
}

/// The editor chrome's `Theme`: Home's tokens mapped onto the shadcn-style
/// slots every widget already reads, so the editor (#30), the Settings
/// modal and the chat panel share Home's v2 look without each widget
/// learning a second palette. The canvas sits on the page background,
/// with the rails and floating chrome on `surface` above it.
pub fn chrome_theme(mode: ThemeMode) -> Theme {
    let p = HomePalette::for_mode(mode);
    let base = match mode {
        ThemeMode::Dark => Theme::dark(),
        ThemeMode::Light => Theme::light(),
    };
    Theme {
        background: p.bg,
        foreground: p.text,
        card: p.surface,
        card_foreground: p.text,
        popover: p.surface,
        popover_foreground: p.text,
        primary: p.accent,
        primary_foreground: p.on_accent,
        muted: p.subtle,
        muted_foreground: p.text_2,
        border: p.border,
        accent: p.subtle,
        accent_foreground: p.text,
        secondary: p.subtle,
        secondary_foreground: p.text,
        input: p.border,
        ring: p.accent,
        // Translucent, unlike `subtle`: the property panel and other action
        // buttons paint this wash over their icon, and the pressed state
        // scales its alpha.
        button_hover: p.hover,
        row_selected: p.subtle,
        user_bubble: p.subtle,
        user_bubble_foreground: p.text,
        muted_subtle: p.text_3,
        status_success: p.ok,
        status_warning: p.warn,
        canvas_surface: p.bg,
        ..base
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color) -> f32 {
        let linear = |v: f32| {
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
        a.max(b) / a.min(b)
    }

    #[test]
    fn text_reads_at_4_5_to_1_on_every_ground_it_sits_on() {
        for (mode, p) in [
            ("dark", HomePalette::dark()),
            ("light", HomePalette::light()),
        ] {
            let theme = chrome_theme(if mode == "dark" {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            });
            let grounds = [("bg", p.bg), ("surface", p.surface), ("subtle", p.subtle)];
            let inks = [
                ("text", p.text),
                ("text_2", p.text_2),
                ("text_3", p.text_3),
                ("ok", p.ok),
                ("warn", p.warn),
            ];
            for (ground, on) in grounds {
                for (ink, color) in inks {
                    let ratio = contrast(color, on);
                    assert!(ratio >= 4.5, "{mode} {ink} on {ground}: {ratio:.2}");
                }
            }
            let pairs = [
                ("text_2 on control", p.text_2, p.control()),
                ("text on segment", p.text, p.segment()),
                ("on_accent", p.on_accent, p.accent),
                ("selection chip", p.selection, p.selection_wash),
                ("component chip", p.component, p.component_wash),
                ("error on surface", theme.destructive, p.surface),
                ("link on surface", p.accent_ink(), p.surface),
                ("link on bg", p.accent_ink(), p.bg),
            ];
            for (name, ink, on) in pairs {
                let ratio = contrast(ink, on);
                assert!(ratio >= 4.5, "{mode} {name}: {ratio:.2}");
            }
        }
    }

    /// A white artboard has to stand out from the light canvas (#402).
    #[test]
    fn the_light_canvas_is_darker_than_a_white_artboard() {
        let ground = chrome_theme(ThemeMode::Light).canvas_surface;
        assert!(contrast(Color::WHITE, ground) > 1.15);
    }

    #[test]
    fn the_hover_wash_lands_near_subtle_over_a_surface() {
        for p in [HomePalette::dark(), HomePalette::light()] {
            let over = |s: f32, h: f32| s * (1.0 - p.hover.a) + h * p.hover.a;
            assert!((over(p.surface.r, p.hover.r) - p.subtle.r).abs() < 4.0 / 255.0);
            assert!((over(p.surface.b, p.hover.b) - p.subtle.b).abs() < 4.0 / 255.0);
        }
    }
}
