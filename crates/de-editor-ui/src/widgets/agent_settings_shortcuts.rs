//! The Shortcuts page (#402): every command that has a chord, under the
//! command palette's headings. Read from the palette's own table, so the two
//! never name different keys.

use crate::theme::Theme;
use crate::widgets::agent_settings_i18n::t as t_settings;
use crate::widgets::agent_settings_metrics::CONTENT_TAIL_PAD;
use crate::widgets::agent_settings_rows::{
    group_title_rect, paint_group_title, paint_row_hairline, paint_row_label, row_height, RowLines,
    GROUP_TITLE_BLOCK_H, SETTINGS_FONT_FAMILY,
};
use crate::widgets::command_palette_icons::chord_keys;
use crate::widgets::label_widths::LabelWidths;
use crate::widgets::PaintCx;
use crate::{Point2D, Rect};
use de_editor_core::command_palette::{PaletteCommand, PaletteGroup};
use de_editor_core::editor_ui_state::EditorUiState;

const KEY_FONT: f32 = 11.0;
const KEY_H: f32 = 20.0;
const KEY_PAD: f32 = 5.0;
const KEY_GAP: f32 = 3.0;

/// Chords that are no palette command: the palette's own, the clipboard's,
/// the Scale tool's and the chat's.
const EXTRA: [(PaletteGroup, &str, &str, &str); 7] = [
    (PaletteGroup::Edit, "tooltip.rail.commands", "⌘K", "Ctrl+K"),
    (PaletteGroup::Edit, "menu.cut", "⌘X", "Ctrl+X"),
    (PaletteGroup::Edit, "menu.copy", "⌘C", "Ctrl+C"),
    (PaletteGroup::Edit, "menu.paste", "⌘V", "Ctrl+V"),
    (
        PaletteGroup::Edit,
        "layerMenu.copyAsPng",
        "⌘⌥C",
        "Ctrl+Alt+C",
    ),
    (PaletteGroup::Edit, "scale.title", "K", "K"),
    (PaletteGroup::Agent, "a11y.aiChat", "⌘J", "Ctrl+J"),
];

const GROUPS: [PaletteGroup; 6] = [
    PaletteGroup::Edit,
    PaletteGroup::View,
    PaletteGroup::Insert,
    PaletteGroup::Selection,
    PaletteGroup::File,
    PaletteGroup::Agent,
];

/// The rows under `group`: label key and chord.
fn rows(group: PaletteGroup) -> impl Iterator<Item = (&'static str, &'static str)> {
    let extra = EXTRA
        .iter()
        .filter(move |(at, ..)| *at == group)
        .map(|(_, label, mac, other)| {
            let windows_or_linux = cfg!(any(target_os = "windows", target_os = "linux"));
            (*label, if windows_or_linux { *other } else { *mac })
        });
    let commands = PaletteCommand::ALL
        .iter()
        .filter(move |command| command.group() == group && !command.chord().is_empty())
        .map(|command| (command.spec().label_key, command.chord()));
    extra.chain(commands)
}

/// Walk the page top to bottom: each heading, then its rows.
fn walk(
    content: Rect,
    mut visit: impl FnMut(PaletteGroup, Rect, Option<(&'static str, &'static str, bool)>),
) -> f32 {
    let mut y = content.origin.y;
    for group in GROUPS {
        let count = rows(group).count();
        if count == 0 {
            continue;
        }
        visit(group, group_title_rect(content, y), None);
        y += GROUP_TITLE_BLOCK_H;
        for (index, (label, chord)) in rows(group).enumerate() {
            let h = row_height(RowLines::One);
            let row = Rect::xywh(content.origin.x, y, content.size.x, h);
            visit(group, row, Some((label, chord, index + 1 == count)));
            y += h;
        }
    }
    y
}

pub(super) fn content_height(content: Rect) -> f32 {
    walk(content, |_, _, _| {}) - content.origin.y + CONTENT_TAIL_PAD
}

pub(super) fn paint_shortcuts_tab(
    cx: &mut PaintCx<'_>,
    theme: &Theme,
    ui: &EditorUiState,
    content: Rect,
) {
    walk(content, |group, rect, row| {
        let Some((label, chord, last)) = row else {
            let title = de_i18n::translate(ui.effective_locale(), group.label_key());
            paint_group_title(cx, theme, rect, title, 0.0);
            return;
        };
        let keys = paint_chord(cx, theme, rect, chord);
        paint_row_label(cx, theme, rect, t_settings(ui, label), None, keys);
        if !last {
            paint_row_hairline(cx, theme, rect);
        }
    });
}

/// Paint `chord` key by key at the right of `row`; returns the width it took.
fn paint_chord(cx: &mut PaintCx<'_>, theme: &Theme, row: Rect, chord: &str) -> f32 {
    let mut chips: Vec<(&str, f32, f32)> = Vec::new();
    for key in chord_keys(chord) {
        let text = LabelWidths::measuring(&mut *cx.backend).styled(
            key,
            KEY_FONT,
            SETTINGS_FONT_FAMILY,
            600,
        );
        chips.push((key, text, (text + 2.0 * KEY_PAD).max(KEY_H)));
    }
    let gaps = chips.len().saturating_sub(1) as f32 * KEY_GAP;
    let width = chips.iter().map(|(_, _, w)| w).sum::<f32>() + gaps;
    let mut x = row.origin.x + row.size.x - width;
    for (key, text, w) in chips {
        let chip = Rect::xywh(x, row.origin.y + (row.size.y - KEY_H) / 2.0, w, KEY_H);
        cx.backend.fill_round_rect(chip, 5.0, theme.muted);
        crate::widgets::agent_settings_rows::paint_run(
            cx,
            key,
            KEY_FONT,
            600,
            theme.foreground,
            Point2D::new(
                x + (w - text) / 2.0,
                jian_widgets::centered_text_baseline_y(chip, KEY_FONT),
            ),
        );
        x += w + KEY_GAP;
    }
    width
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_with_a_chord_is_listed_once() {
        let listed: Vec<_> = GROUPS.iter().flat_map(|group| rows(*group)).collect();
        for command in PaletteCommand::ALL {
            let row = (command.spec().label_key, command.chord());
            let times = listed.iter().filter(|listed| **listed == row).count();
            assert_eq!(times, usize::from(!row.1.is_empty()), "{row:?}");
        }
        assert!(listed.len() > 30);
    }
}
