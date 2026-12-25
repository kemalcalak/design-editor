use super::fuzzy::fuzzy_score;
use super::*;
use crate::find_layers::tests::multi_page_state;
use de_i18n::Locale;

fn type_text(state: &mut EditorState, text: &str) {
    for c in text.chars() {
        command_palette_text(state, c, 0);
    }
}

fn labels(state: &EditorState) -> Vec<String> {
    state
        .editor_ui
        .command_palette
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .map(|row| row.label.to_string())
        .collect()
}

#[test]
fn fuzzy_ranks_exact_prefix_word_substring_subsequence() {
    let exact = fuzzy_score("save", "Save").unwrap();
    let prefix = fuzzy_score("save", "Save As…").unwrap();
    let word = fuzzy_score("as", "Save As…").unwrap();
    let substring = fuzzy_score("ave", "Save").unwrap();
    let subsequence = fuzzy_score("dpl", "Duplicate").unwrap();
    assert!(exact > prefix && prefix > word && word > substring && substring > subsequence);
    assert!(fuzzy_score("zzz", "Duplicate").is_none());
    assert_eq!(fuzzy_score("", "anything"), Some(0));
    // A shorter label wins within a tier.
    assert!(fuzzy_score("gr", "Group").unwrap() > fuzzy_score("gr", "Group Selection").unwrap());
}

#[test]
fn every_command_label_is_translated() {
    for command in PaletteCommand::ALL {
        let key = command.spec().label_key;
        for locale in Locale::ALL {
            assert_ne!(
                de_i18n::translate(locale, key),
                key,
                "{key} missing in {locale:?}"
            );
        }
    }
}

#[test]
fn empty_query_lists_every_command_with_its_chord() {
    let mut state = multi_page_state();
    state.toggle_command_palette(PaletteMode::Commands, 0);
    let palette = state.editor_ui.command_palette.as_ref().unwrap();
    // All but Combine as variants, which needs two masters selected.
    assert_eq!(palette.rows.len(), PaletteCommand::ALL.len() - 1);
    let undo = palette
        .rows
        .iter()
        .find(|row| row.item == PaletteItem::Command(PaletteCommand::Undo))
        .unwrap();
    assert_eq!(undo.trailing, PaletteCommand::Undo.chord());
    assert!(!undo.trailing.is_empty());
}

#[test]
fn query_ranks_commands_pages_and_components() {
    let mut state = multi_page_state();
    state.toggle_command_palette(PaletteMode::Commands, 0);
    type_text(&mut state, "dupl");
    assert_eq!(labels(&state)[0], "Duplicate");
    command_palette_select_all(&mut state);
    type_text(&mut state, "settings");
    let palette = state.editor_ui.command_palette.as_ref().unwrap();
    assert_eq!(palette.rows[0].item, PaletteItem::Page(1), "page by name");
    command_palette_select_all(&mut state);
    type_text(&mut state, "button");
    let palette = state.editor_ui.command_palette.as_ref().unwrap();
    assert!(palette
        .rows
        .iter()
        .any(|row| row.item == PaletteItem::Component(NodeId::new("btn-master"))));
    // English keywords find a command in any locale.
    state.editor_ui.locale = Locale::Tr;
    command_palette_select_all(&mut state);
    type_text(&mut state, "redo");
    let palette = state.editor_ui.command_palette.as_ref().unwrap();
    assert_eq!(
        palette.rows[0].item,
        PaletteItem::Command(PaletteCommand::Redo)
    );
}

#[test]
fn arrows_wrap_and_enter_runs_the_highlighted_command() {
    let mut state = multi_page_state();
    state.toggle_command_palette(PaletteMode::Commands, 0);
    assert_eq!(command_palette_move(&mut state, -1), Some(true));
    let last = PaletteCommand::ALL.len() - 2;
    let palette = state.editor_ui.command_palette.as_ref().unwrap();
    assert_eq!(palette.highlighted, last);
    assert!(palette.scroll.offset > 0.0, "the highlight stays in view");
    command_palette_move(&mut state, 1);
    assert_eq!(
        state
            .editor_ui
            .command_palette
            .as_ref()
            .unwrap()
            .highlighted,
        0
    );
    type_text(&mut state, "group");
    let outcome = command_palette_activate(&mut state, false);
    assert_eq!(
        outcome,
        Some(PaletteOutcome::Command(PaletteCommand::Group))
    );
    assert!(!state.command_palette_open());
    assert_eq!(command_palette_activate(&mut state, false), None);
}

#[test]
fn same_chord_closes_other_chord_switches_mode() {
    let mut state = multi_page_state();
    state.toggle_command_palette(PaletteMode::Commands, 0);
    type_text(&mut state, "abc");
    state.toggle_command_palette(PaletteMode::FindLayers, 0);
    let palette = state.editor_ui.command_palette.as_ref().unwrap();
    assert_eq!(palette.mode, PaletteMode::FindLayers);
    assert_eq!(palette.input.text(), "");
    state.toggle_command_palette(PaletteMode::FindLayers, 0);
    assert!(!state.command_palette_open());
}

#[test]
fn find_enter_selects_a_match_on_its_page() {
    let mut state = multi_page_state();
    state.toggle_command_palette(PaletteMode::FindLayers, 0);
    type_text(&mut state, "again");
    let outcome = command_palette_activate(&mut state, false);
    assert_eq!(
        outcome,
        Some(PaletteOutcome::Frame(vec![NodeId::new("signin2")]))
    );
    assert_eq!(state.ui.active_page_index, 1);
    assert_eq!(state.selection.anchor.as_str(), "signin2");
}

#[test]
fn find_shift_enter_selects_all_matches_on_the_highlighted_page() {
    let mut state = multi_page_state();
    state.toggle_command_palette(PaletteMode::FindLayers, 0);
    type_text(&mut state, "type:text");
    let palette = state.editor_ui.command_palette.as_ref().unwrap();
    assert!(palette.summary.contains('3'), "{}", palette.summary);
    assert!(
        palette.summary.contains('2'),
        "on 2 pages: {}",
        palette.summary
    );
    // Highlight the first match on page 2.
    command_palette_move(&mut state, 1);
    let outcome = command_palette_activate(&mut state, true).unwrap();
    let PaletteOutcome::Frame(ids) = outcome else {
        panic!("expected a frame, got {outcome:?}");
    };
    assert_eq!(ids.len(), 2);
    assert_eq!(state.ui.active_page_index, 1);
    assert_eq!(state.selection.set.len(), 2);
}

#[test]
fn find_replace_field_rewrites_text_and_stays_open() {
    let mut state = multi_page_state();
    state.toggle_command_palette(PaletteMode::FindLayers, 0);
    type_text(&mut state, "sign in");
    assert_eq!(command_palette_tab(&mut state, 0), Some(true));
    type_text(&mut state, "Log in");
    let outcome = command_palette_activate(&mut state, false);
    assert_eq!(outcome, Some(PaletteOutcome::Replaced(2)));
    let palette = state.editor_ui.command_palette.as_ref().unwrap();
    assert_eq!(palette.input.text(), "sign in", "the query is untouched");
    assert!(palette.summary.contains('2'));
    assert!(state.undo(), "one undo step");
}

#[test]
fn find_layers_command_switches_mode_in_place() {
    let mut state = multi_page_state();
    state.toggle_command_palette(PaletteMode::Commands, 0);
    type_text(&mut state, "find layers");
    assert_eq!(
        command_palette_activate(&mut state, false),
        Some(PaletteOutcome::Nothing)
    );
    let palette = state.editor_ui.command_palette.as_ref().unwrap();
    assert_eq!(palette.mode, PaletteMode::FindLayers);
}

#[test]
fn the_palette_input_owns_the_caret() {
    let mut state = multi_page_state();
    state.toggle_command_palette(PaletteMode::FindLayers, 0);
    type_text(&mut state, "x");
    assert_eq!(
        state.active_text_input().map(|input| input.text()),
        Some("x")
    );
    command_palette_tab(&mut state, 0);
    type_text(&mut state, "y");
    assert_eq!(
        state.active_text_input().map(|input| input.text()),
        Some("y")
    );
    assert_eq!(command_palette_escape(&mut state), Some(true));
    assert!(state.active_text_input().is_none() || !state.command_palette_open());
}

#[test]
fn opening_ends_an_inline_text_edit() {
    let mut state = multi_page_state();
    assert!(state.start_text_edit(NodeId::new("title")));
    state.toggle_command_palette(PaletteMode::FindLayers, 0);
    assert!(state.ui.text_editing.is_none());
    assert_eq!(
        state.active_text_input().map(|input| input.text()),
        Some("")
    );
}

#[test]
fn shift_enter_and_replace_cover_matches_past_the_rows() {
    let many = crate::find_layers::MAX_FIND_RESULTS + 5;
    let children: Vec<serde_json::Value> = (0..many)
        .map(|i| serde_json::json!({"type": "text", "id": format!("t{i}"), "content": "Buy"}))
        .collect();
    let doc = serde_json::json!({"version": "1.0.0", "children": children});
    let mut state = EditorState::from_document(
        jian_ops_schema::load_str(&doc.to_string())
            .expect("fixture")
            .value,
    );
    state.toggle_command_palette(PaletteMode::FindLayers, 0);
    type_text(&mut state, "buy");
    let outcome = command_palette_activate(&mut state, true).unwrap();
    let PaletteOutcome::Frame(ids) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(ids.len(), many);
    state.toggle_command_palette(PaletteMode::FindLayers, 0);
    type_text(&mut state, "buy");
    command_palette_tab(&mut state, 0);
    type_text(&mut state, "Get");
    assert_eq!(
        command_palette_activate(&mut state, false),
        Some(PaletteOutcome::Replaced(many))
    );
}

fn groups(state: &EditorState) -> Vec<Option<PaletteGroup>> {
    let palette = state.editor_ui.command_palette.as_ref().unwrap();
    let mut groups: Vec<_> = palette.rows.iter().map(|row| row.group).collect();
    groups.dedup();
    groups
}

/// Each group is listed once, the best match's first, so Enter runs it.
#[test]
fn rows_stand_in_groups_led_by_the_best_match() {
    let mut state = multi_page_state();
    state.toggle_command_palette(PaletteMode::Commands, 0);
    use PaletteGroup::{Agent, Edit, File, Insert, Selection, View};
    let expected = [Insert, View, Edit, File, Agent, Selection].map(Some);
    assert_eq!(groups(&state), expected, "nothing selected");
    state.close_command_palette();
    state.set_single_selection(NodeId::new("hero"));
    state.toggle_command_palette(PaletteMode::Commands, 0);
    assert_eq!(groups(&state)[..2], [Insert, Selection].map(Some));
    let first = state.editor_ui.command_palette.as_ref().unwrap().rows[0]
        .item
        .clone();
    assert_eq!(
        first,
        PaletteItem::Command(PaletteCommand::ToolFrame),
        "Enter on an empty query must not change the document"
    );

    for query in ["s", "group", "save", "chat", "new", "e", "co"] {
        command_palette_select_all(&mut state);
        type_text(&mut state, query);
        let seen = groups(&state);
        let mut once = seen.clone();
        once.sort();
        once.dedup();
        assert_eq!(once.len(), seen.len(), "{query}: {seen:?}");
        let rows = &state.editor_ui.command_palette.as_ref().unwrap().rows;
        let best = rows.iter().map(|row| row.score).max().unwrap();
        assert_eq!(rows[0].score, best, "{query}");
    }
}

/// Up and Down keep the row, and the caption over a group's first row, in
/// the window at both densities.
#[test]
fn the_highlight_stays_in_view_with_its_caption() {
    use crate::chrome_metrics::ChromeDensity;
    for density in ChromeDensity::ALL {
        let mut state = multi_page_state();
        state.editor_ui.set_chrome_density(density);
        state.toggle_command_palette(PaletteMode::Commands, 0);
        let m = density.metrics();
        for delta in [1, -1] {
            for _ in 0..PaletteCommand::ALL.len() {
                command_palette_move(&mut state, delta);
                let palette = state.editor_ui.command_palette.as_ref().unwrap();
                let index = palette.highlighted;
                let mut top = palette.row_top(index, m) - palette.scroll.offset;
                let bottom = top + m.palette_row_height;
                if palette.starts_group(index) {
                    top -= m.palette_group_height;
                }
                assert!(top >= -0.01, "{density:?} row {index}: {top}");
                assert!(bottom <= palette.list_window(m) + 0.01, "row {index}");
                assert!(palette.scroll.offset >= 0.0);
            }
        }
    }
}

#[test]
fn what_is_typed_can_be_handed_to_the_agent() {
    let mut state = multi_page_state();
    state.toggle_command_palette(PaletteMode::Commands, 0);
    assert_eq!(
        command_palette_ask_agent(&mut state),
        Some(PaletteOutcome::Nothing),
        "nothing typed"
    );
    type_text(&mut state, " zzqx ");
    assert_eq!(labels(&state), ["\u{201c}zzqx\u{201d}"]);
    let ask = PaletteOutcome::AskAgent("zzqx".into());
    assert_eq!(
        command_palette_activate(&mut state, false),
        Some(ask.clone())
    );
    // From any row, with its own chord.
    state.toggle_command_palette(PaletteMode::Commands, 0);
    type_text(&mut state, "zzqx");
    assert_eq!(command_palette_ask_agent(&mut state), Some(ask));
    assert!(!state.command_palette_open());
}

/// A library full of matches must not push the commands out.
#[test]
fn many_matching_components_leave_the_commands_listed() {
    let masters: Vec<_> = (0..260)
        .map(|i| {
            serde_json::json!({"type": "frame", "id": format!("c{i}"),
                "name": format!("Group card {i}"), "reusable": true, "width": 10, "height": 10})
        })
        .collect();
    let doc = serde_json::json!({"version": "1.0.0", "children": masters}).to_string();
    let mut state =
        EditorState::from_document(jian_ops_schema::load_str(&doc).expect("fixture").value);
    state.toggle_command_palette(PaletteMode::Commands, 0);
    type_text(&mut state, "group");
    let rows = &state.editor_ui.command_palette.as_ref().unwrap().rows;
    let components = |row: &&PaletteRow| matches!(row.item, PaletteItem::Component(_));
    assert!(rows.iter().filter(components).count() > 150);
    let group = PaletteItem::Command(PaletteCommand::Group);
    assert!(rows.iter().any(|row| row.item == group));
}
