//! Building the palette's rows (#395): ranked commands, pages, components,
//! variables and recent files for the Commands mode; ranked layer matches
//! and the footer summary for Find layers.

use std::borrow::Cow;

use de_i18n::{translate, translate_with, Locale};

use super::fuzzy::fuzzy_score;
use super::{PaletteCommand, PaletteGroup, PaletteItem, PaletteRow};
use crate::find_layers::{document_pages, find_layers, FindQuery, MatchField};
use crate::{EditorState, NodeId, PenNodeExt};

/// A text match's content is cut to this many chars in its row.
const SNIPPET_CHARS: usize = 80;
/// Rows the Commands mode keeps for a query.
const MAX_COMMAND_ROWS: usize = 200;

fn command_score(query: &str, locale: Locale, command: PaletteCommand) -> Option<u32> {
    let spec = command.spec();
    let localized = fuzzy_score(query, translate(locale, spec.label_key));
    let english = fuzzy_score(query, translate(Locale::EnUs, spec.label_key));
    // A keyword hit counts for less than a label hit.
    let keywords = fuzzy_score(query, spec.keywords).map(|score| score / 2);
    localized.max(english).max(keywords)
}

fn command_row(
    locale: Locale,
    command: PaletteCommand,
    selected: Option<&str>,
    score: u32,
) -> PaletteRow {
    let group = command.group();
    // A selection command says what it acts on.
    let secondary = selected
        .filter(|_| group == PaletteGroup::Selection)
        .map_or(Cow::Borrowed(""), |name| Cow::Owned(name.to_string()));
    PaletteRow {
        item: PaletteItem::Command(command),
        group: Some(group),
        label: Cow::Borrowed(translate(locale, command.spec().label_key)),
        secondary,
        trailing: Cow::Borrowed(command.chord()),
        score,
    }
}

/// Combine as variants needs two masters, and nothing says so elsewhere; the
/// other commands are listed whatever is selected.
fn listed(state: &EditorState, command: PaletteCommand) -> bool {
    command != PaletteCommand::CombineVariants
        || matches!(
            state.panel_variants(),
            crate::component_set::PanelVariants::Combine { .. }
        )
}

/// The one selected layer's name.
fn selected_name(state: &EditorState) -> Option<&str> {
    if state.selection_count() != 1 {
        return None;
    }
    let name = state.selected_node()?.base().name.as_deref()?.trim();
    (!name.is_empty()).then_some(name)
}

/// Put the rows under their headings. The group holding the best match comes
/// first, so Enter always runs the best match. With nothing typed Enter must
/// not change the document, so the tools lead: the selection's commands come
/// second, or last while nothing is selected.
fn grouped(state: &EditorState, mut rows: Vec<PaletteRow>) -> Vec<PaletteRow> {
    let nothing_selected = state.selection_count() == 0;
    let best = |group: Option<PaletteGroup>| {
        rows.iter()
            .filter(|row| row.group == group)
            .map(|row| row.score)
            .max()
    };
    let keys: Vec<_> = rows
        .iter()
        .map(|row| {
            let place = match row.group {
                Some(PaletteGroup::Insert) => 0,
                Some(PaletteGroup::Selection) if nothing_selected => 2,
                _ => 1,
            };
            let score = std::cmp::Reverse(best(row.group));
            (score, place, row.group, std::cmp::Reverse(row.score))
        })
        .collect();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|&i| keys[i]);
    order
        .into_iter()
        .map(|i| std::mem::replace(&mut rows[i], EMPTY_ROW))
        .collect()
}

const EMPTY_ROW: PaletteRow = PaletteRow {
    item: PaletteItem::Page(0),
    group: None,
    label: Cow::Borrowed(""),
    secondary: Cow::Borrowed(""),
    trailing: Cow::Borrowed(""),
    score: 0,
};

/// The last row: what was typed, for the agent.
pub(super) fn ask_agent_row(state: &EditorState, raw: &str) -> Option<PaletteRow> {
    let request = raw.trim();
    if request.is_empty() {
        return None;
    }
    let locale = state.editor_ui.effective_locale();
    let label = match selected_name(state) {
        Some(name) => translate_with(
            locale,
            "palette.askAgentWith",
            &[("query", request), ("name", name)],
        ),
        None => translate_with(locale, "palette.askAgent", &[("query", request)]),
    };
    Some(PaletteRow {
        item: PaletteItem::AskAgent(request.to_string()),
        group: Some(PaletteGroup::Agent),
        label: Cow::Owned(label),
        secondary: Cow::Borrowed(""),
        trailing: Cow::Borrowed(ASK_CHORD),
        score: 0,
    })
}

const ASK_CHORD: &str = if cfg!(any(target_os = "windows", target_os = "linux")) {
    "Ctrl+Enter"
} else {
    "⌘↵"
};

fn file_name_and_folder(path: &str) -> (String, String) {
    let path = std::path::Path::new(path);
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let folder = path
        .parent()
        .map(|parent| parent.to_string_lossy().into_owned())
        .unwrap_or_default();
    (name, folder)
}

/// Commands mode: every command when nothing is typed, else everything
/// that matches, best first within its group (ties keep the source order:
/// commands, pages, components, variables, recent files).
pub(super) fn command_rows(state: &EditorState, raw: &str) -> Vec<PaletteRow> {
    let locale = state.editor_ui.effective_locale();
    let query = raw.trim().to_lowercase();
    let selected = selected_name(state);
    let commands = PaletteCommand::ALL
        .into_iter()
        .filter(|&command| listed(state, command));
    if query.is_empty() {
        let rows = commands.map(|command| command_row(locale, command, selected, 0));
        return grouped(state, rows.collect());
    }
    let mut rows: Vec<PaletteRow> = commands
        .filter_map(|command| {
            command_score(&query, locale, command)
                .map(|score| command_row(locale, command, selected, score))
        })
        .collect();
    let kind = |key: &'static str| Cow::Borrowed(translate(locale, key));
    if state
        .doc
        .pages
        .as_ref()
        .is_some_and(|pages| !pages.is_empty())
    {
        for (index, name, _) in document_pages(state) {
            if let Some(score) = fuzzy_score(&query, name) {
                rows.push(PaletteRow {
                    item: PaletteItem::Page(index),
                    group: Some(PaletteGroup::View),
                    label: Cow::Owned(name.to_string()),
                    secondary: kind("palette.kind.page"),
                    trailing: Cow::Borrowed(""),
                    score,
                });
            }
        }
    }
    for component in state.components.sorted_options().iter() {
        if let Some(score) = fuzzy_score(&query, &component.name) {
            rows.push(PaletteRow {
                item: PaletteItem::Component(NodeId::new(component.id.as_str())),
                group: Some(PaletteGroup::Insert),
                label: Cow::Owned(component.name.clone()),
                secondary: kind("palette.kind.component"),
                trailing: Cow::Borrowed(""),
                score,
            });
        }
    }
    if let Some(variables) = state.doc.variables.as_ref() {
        for name in variables.keys() {
            if let Some(score) = fuzzy_score(&query, name) {
                rows.push(PaletteRow {
                    item: PaletteItem::Variable(name.clone()),
                    group: Some(PaletteGroup::View),
                    label: Cow::Owned(name.clone()),
                    secondary: kind("palette.kind.variable"),
                    trailing: Cow::Borrowed(""),
                    score,
                });
            }
        }
    }
    for (index, recent) in state.editor_ui.visible_recent().enumerate() {
        let (name, folder) = file_name_and_folder(&recent.path);
        if let Some(score) = fuzzy_score(&query, &name) {
            rows.push(PaletteRow {
                item: PaletteItem::RecentFile(index),
                group: Some(PaletteGroup::File),
                label: Cow::Owned(name),
                secondary: Cow::Owned(match folder.is_empty() {
                    true => kind("palette.kind.recent").into_owned(),
                    false => format!("{} · {folder}", kind("palette.kind.recent")),
                }),
                trailing: Cow::Borrowed(""),
                score,
            });
        }
    }
    // The best ones, whatever group they are in: a library full of matching
    // components must not push the commands out.
    rows.sort_by_key(|row| std::cmp::Reverse(row.score));
    rows.truncate(MAX_COMMAND_ROWS);
    grouped(state, rows)
}

fn snippet(text: &str) -> String {
    let mut out: String = text.chars().take(SNIPPET_CHARS).collect();
    if text.chars().nth(SNIPPET_CHARS).is_some() {
        out.push('…');
    }
    out
}

/// Find mode: the ranked matches and the footer summary.
pub(super) fn find_rows(state: &EditorState, query: &FindQuery) -> (Vec<PaletteRow>, String) {
    let locale = state.editor_ui.effective_locale();
    if query.is_empty() {
        return (
            Vec::new(),
            translate(locale, "palette.findHelp").to_string(),
        );
    }
    let results = find_layers(state, query);
    let multi_page = state.page_count() > 1;
    let page_names: Vec<&str> = document_pages(state)
        .into_iter()
        .map(|(_, name, _)| name)
        .collect();
    let rows = results
        .matches
        .into_iter()
        .map(|found| {
            let secondary = match found.field {
                MatchField::Text => found.snippet.as_deref().map(snippet).unwrap_or_default(),
                MatchField::Id => found.node_id.as_str().to_string(),
                MatchField::Name | MatchField::Filter => String::new(),
            };
            let trailing = match page_names.get(found.page_index) {
                Some(name) if multi_page => Cow::Owned(name.to_string()),
                _ => Cow::Borrowed(found.kind),
            };
            PaletteRow {
                label: Cow::Owned(found.name.clone()),
                secondary: Cow::Owned(secondary),
                trailing,
                score: found.score,
                group: None,
                item: PaletteItem::Layer(found),
            }
        })
        .collect();
    (rows, match_summary(locale, results.total, results.pages))
}

/// `12 matches on 3 pages` / `1 match` / `No matches`.
pub(super) fn match_summary(locale: Locale, total: usize, pages: usize) -> String {
    if total == 0 {
        return translate(locale, "palette.noResults").to_string();
    }
    let count = total.to_string();
    let key = match de_i18n::plural_category(locale, total as i64) {
        de_i18n::PluralCategory::One => "palette.matches_one",
        _ => "palette.matches_other",
    };
    let mut summary = translate_with(locale, key, &[("count", count.as_str())]);
    if pages > 1 {
        let pages = pages.to_string();
        summary.push_str(" · ");
        summary.push_str(&translate_with(
            locale,
            "palette.onPages",
            &[("count", pages.as_str())],
        ));
    }
    summary
}

/// `Replaced in 4 layers`.
pub(super) fn replaced_summary(locale: Locale, count: usize) -> String {
    let key = match de_i18n::plural_category(locale, count as i64) {
        de_i18n::PluralCategory::One => "palette.replaced_one",
        _ => "palette.replaced_other",
    };
    let count = count.to_string();
    translate_with(locale, key, &[("count", count.as_str())])
}
