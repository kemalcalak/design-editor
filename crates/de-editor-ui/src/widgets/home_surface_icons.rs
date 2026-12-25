//! The lucide glyphs Home and the floating chrome need that the shared
//! `icons` catalogue does not carry. Kept here rather than in `icons.rs`, which sits at the
//! 800-line cap; the d-strings are lucide's 24×24 stroke art.

use crate::widgets::icons::{draw_icon, Icon};
use crate::{Color, Point2D, RenderBackend};

/// A glyph Home or the chrome paints: a shared catalogue icon or one of the extras
/// below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeGlyph {
    Shared(Icon),
    Monitor,
    Tablet,
    File,
    List,
    Plug,
    Presentation,
    Command,
}

impl HomeGlyph {
    fn paths(self) -> &'static [&'static str] {
        match self {
            Self::Shared(icon) => icon.paths(),
            Self::Command => {
                &["M15 6v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3V6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3"]
            }
            Self::Monitor => &[
                "M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z",
                "M8 21h8",
                "M12 17v4",
            ],
            Self::Tablet => &[
                "M6 2h12a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z",
                "M12 18h.01",
            ],
            Self::File => &[
                "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z",
                "M14 2v4a2 2 0 0 0 2 2h4",
            ],
            Self::List => &[
                "M3 12h.01",
                "M3 18h.01",
                "M3 6h.01",
                "M8 12h13",
                "M8 18h13",
                "M8 6h13",
            ],
            Self::Plug => &[
                "M12 22v-5",
                "M9 8V2",
                "M15 8V2",
                "M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z",
            ],
            Self::Presentation => &[
                "M2 3h20",
                "M21 3v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V3",
                "m7 21 5-5 5 5",
            ],
        }
    }
}

/// The strokes of `glyph`, in a 24×24 box.
pub fn glyph_paths(glyph: HomeGlyph) -> &'static [&'static str] {
    glyph.paths()
}

/// Stroke `glyph` into the `size`-px square at `top_left`.
pub(crate) fn draw_glyph(
    backend: &mut dyn RenderBackend,
    glyph: HomeGlyph,
    top_left: Point2D,
    size: f32,
    color: Color,
    stroke_width: f32,
) {
    if let HomeGlyph::Shared(icon) = glyph {
        draw_icon(backend, icon, top_left, size, color, stroke_width);
        return;
    }
    for d in glyph.paths() {
        backend.stroke_svg_path(d, top_left, size, color, stroke_width);
    }
}
