//! The composer over the canvas (#402): what each state shows, that a
//! press lands on the box that was painted, and that every label fits in
//! all 15 locales and both densities.

use super::ai_chat_composer::{ComposerBar, ComposerLayout, TABS};
use super::ai_chat_composer_hit::{next_deadline_ms, tooltip_due, ComposerCursor};
use super::ai_chat_hit::AIChatHit;
use super::ai_chat_panel::AIChatPlaceholder;
use super::chrome_tooltip::TOOLTIP_DWELL_MS;
use super::label_fit_test_support::{assert_inside, run};
use super::label_widths::{reset, LabelWidths};
use super::test_family_gap_backend::FamilyGapBackend;
use crate::widgets::{PaintCx, Widget};
use crate::{Point2D, Rect};
use de_editor_core::chat::{AgentProvider, ChatMessage, ModelEntry};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::{
    ChatActivity, ChatActivityStatus, ChatFooterButton, ChatHeaderButton, EditorState, NodeId,
};
use de_i18n::Locale;

const DOC: &str = r##"{"version":"1.0.0","children":[
 {"type":"frame","id":"card","name":"Start button","x":0,"y":0,"width":94,"height":36},
 {"type":"frame","id":"long","name":"Quarterly revenue overview for the finance team","x":0,"y":50,"width":94,"height":36},
 {"type":"frame","id":"master","name":"Team","reusable":true,"x":0,"y":100,"width":94,"height":36}
]}"##;
const LONG: &str = "Make it larger, keep the padding and use the ink colour for the label, \
                    then line the three plan cards up with it so the row reads as one block.";

fn state(density: ChromeDensity) -> EditorState {
    let document = jian_ops_schema::load_str(DOC).expect("fixture").value;
    let mut state = EditorState::from_document(document);
    state.editor_ui.chrome_density = density;
    state.editor_ui.agent_settings.connected[AgentProvider::ClaudeCode.index()] = true;
    state.chat.available_models = vec![ModelEntry::new(
        AgentProvider::ClaudeCode,
        "claude-opus",
        "Claude Opus",
    )];
    assert!(
        state.editor_ui.chat_composer_only(),
        "fixture is over the canvas"
    );
    state
}

fn select(state: &mut EditorState, id: &str) {
    state.set_single_selection(NodeId::new(id));
}

fn type_in(state: &mut EditorState, text: &str) {
    state.chat.set_input_text(text);
    state.chat.focus_input_at_end(0);
}

fn work(state: &mut EditorState) {
    let step = |title: &str, status| ChatActivity {
        id: title.into(),
        title: title.into(),
        detail: None,
        status,
        content_offset: None,
    };
    let mut reply = ChatMessage::assistant("");
    reply.streaming = true;
    reply.activities = vec![
        step("Restyle", ChatActivityStatus::Running),
        step("Check", ChatActivityStatus::Pending),
    ];
    state.chat.messages.push(reply);
}

/// A turn that ended with `reply` while the chat was closed.
fn answered(state: &mut EditorState, reply: &str) {
    state.chat.messages.push(ChatMessage::user("Bolder"));
    state.chat.messages.push(ChatMessage::assistant(reply));
    state.chat.reply_unseen = true;
    state.sync_reply_notice();
}

/// Every state the composer has, as `(name, set up)`.
type SetUp = fn(&mut EditorState);
const STATES: &[(&str, SetUp)] = &[
    ("idle", |_| {}),
    ("selection", |s| select(s, "card")),
    ("long selection", |s| select(s, "long")),
    ("component", |s| select(s, "master")),
    ("focused", |s| {
        select(s, "card");
        type_in(s, "");
    }),
    ("typing", |s| {
        select(s, "long");
        type_in(s, "Wider");
    }),
    ("multi-line", |s| {
        select(s, "card");
        type_in(s, LONG);
    }),
    ("working", work),
    ("answered", |s| {
        answered(s, "The hero is bolder now, and the cards line up.")
    }),
    ("no provider", |s| {
        s.editor_ui.agent_settings.connected = Default::default();
        s.chat.available_models.clear();
    }),
    ("no provider, selection", |s| {
        s.editor_ui.agent_settings.connected = Default::default();
        s.chat.available_models.clear();
        select(s, "long");
        type_in(s, "");
    }),
];

/// The narrowest pill the host places, then the resting and focused widths.
fn widths(density: ChromeDensity) -> [f32; 3] {
    let m = density.metrics();
    [240.0, m.composer_width, m.composer_focus_width]
}

/// Paint the way the host does: resolve the height with real widths, then
/// paint into that rect. The cached layout after it is what a press reads.
fn paint(panel: &AIChatPlaceholder<'_>, width: f32) -> (FamilyGapBackend, Rect, ComposerLayout) {
    reset();
    let mut backend = FamilyGapBackend::chrome_strict();
    let height = panel.composer_only_height_with(width, &mut LabelWidths::measuring(&mut backend));
    let rect = Rect::xywh(100.0, 700.0 - height, width, height);
    panel.paint(
        &mut PaintCx {
            backend: &mut backend,
        },
        rect,
    );
    let layout = panel.composer_layout(rect);
    (backend, rect, layout)
}

fn centre(rect: Rect) -> Point2D {
    Point2D::new(
        rect.origin.x + rect.size.x / 2.0,
        rect.origin.y + rect.size.y / 2.0,
    )
}

fn right(rect: Rect) -> f32 {
    rect.origin.x + rect.size.x
}

fn within(inner: Rect, outer: Rect) -> bool {
    inner.origin.x >= outer.origin.x - 0.01
        && inner.origin.y >= outer.origin.y - 0.01
        && right(inner) <= right(outer) + 0.01
        && inner.origin.y + inner.size.y <= outer.origin.y + outer.size.y + 0.01
}

#[test]
fn every_box_fits_and_every_label_is_whole_in_every_locale() {
    for density in ChromeDensity::ALL {
        for locale in Locale::ALL {
            for width in widths(density) {
                for (name, set_up) in STATES {
                    let mut state = state(density);
                    state.editor_ui.locale = locale;
                    set_up(&mut state);
                    let panel = AIChatPlaceholder::from_editor(&state);
                    let (backend, rect, layout) = paint(&panel, width);
                    let what = format!("{density:?} {locale:?} {width} {name}");

                    // The row, left to right, without touching.
                    let mut row = vec![layout.plus];
                    row.extend(layout.style);
                    row.extend(layout.selection.map(|chip| chip.rect));
                    if !layout.stacked {
                        row.push(layout.field);
                    }
                    row.extend([layout.model, layout.send]);
                    for pair in row.windows(2) {
                        assert!(
                            right(pair[0]) <= pair[1].origin.x + 0.01,
                            "{what}: {pair:?} overlap"
                        );
                    }
                    for inner in &row {
                        assert!(
                            within(*inner, layout.card),
                            "{what}: {inner:?} leaves the pill"
                        );
                    }
                    assert!(
                        within(layout.card, rect),
                        "{what}: the pill leaves its rect"
                    );
                    assert_eq!(
                        layout.card.origin.y + layout.card.size.y,
                        rect.origin.y + rect.size.y,
                        "{what}: anchored to the bottom"
                    );

                    match layout.bar {
                        Some(ComposerBar::Tabs {
                            rect: bar,
                            items,
                            labelled,
                        }) => {
                            assert!(within(bar, rect), "{what}: the bar leaves the rect");
                            for (tab, item) in TABS.into_iter().zip(items) {
                                assert!(within(item, bar), "{what}: {item:?} leaves the bar");
                                if labelled {
                                    let label = panel.composer_tab_label(tab);
                                    assert_inside(run(&backend, label, &what), item, 0.0, &what);
                                }
                            }
                        }
                        Some(ComposerBar::Run { rect: bar, stop }) => {
                            assert!(within(bar, rect) && within(stop, bar), "{what}: Stop");
                            let label = panel.t("settings.mcp.stop");
                            assert_inside(run(&backend, label, &what), stop, 0.0, &what);
                        }
                        Some(ComposerBar::Reply {
                            rect: bar,
                            open,
                            labelled,
                            dismiss,
                        }) => {
                            assert!(within(bar, rect) && within(open, bar), "{what}: the bar");
                            assert!(within(dismiss, bar), "{what}: the cross");
                            assert!(right(open) <= dismiss.origin.x, "{what}: overlap");
                            if labelled {
                                let label = panel.t("composer.openChat");
                                assert_inside(run(&backend, label, &what), open, 0.0, &what);
                            }
                            let line = backend
                                .runs
                                .iter()
                                .find(|run| run.text.starts_with("The"))
                                .unwrap_or_else(|| panic!("{what}: the reply is not named"));
                            assert!(
                                line.right_edge() <= open.origin.x,
                                "{what}: over the button"
                            );
                        }
                        None => {}
                    }
                    if layout.model_labelled {
                        let label = if panel.usable_agent {
                            "Claude Opus"
                        } else {
                            panel.label_no_models.as_str()
                        };
                        assert_inside(run(&backend, label, &what), layout.model, 0.0, &what);
                    }
                    // Whatever the draft's field shows is whole and inside.
                    if state.chat.input.text().is_empty() {
                        let hint = panel
                            .composer_placeholder(layout.field.size.x, &mut LabelWidths::cached());
                        if !hint.is_empty() {
                            assert_inside(run(&backend, hint, &what), layout.field, 0.0, &what);
                        }
                        // The design's own widths always have room to ask.
                        assert!(
                            width < 420.0 || !hint.is_empty(),
                            "{what}: no placeholder fits"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_press_lands_on_the_painted_box_in_both_densities() {
    for density in ChromeDensity::ALL {
        let mut state = state(density);
        select(&mut state, "card");
        type_in(&mut state, "Wider");
        let panel = AIChatPlaceholder::from_editor(&state);
        let (backend, rect, layout) = paint(&panel, density.metrics().composer_focus_width);
        let chip = layout.selection.expect("a selection has a chip");
        let Some(ComposerBar::Tabs { items, .. }) = layout.bar else {
            panic!("a focused composer has its bar");
        };
        // These boxes are filled, so paint itself says where they are.
        for painted in [layout.card, chip.rect, layout.send] {
            assert!(
                backend.round_fills.contains(&painted),
                "{density:?}: {painted:?} was not painted"
            );
        }
        let hit = |at: Rect| panel.hit_test(rect, centre(at));
        assert_eq!(hit(layout.plus), Some(AIChatHit::TogglePlusMenu));
        assert_eq!(hit(layout.model), Some(AIChatHit::ToggleModelPicker));
        assert_eq!(hit(layout.send), Some(AIChatHit::Send));
        assert_eq!(
            hit(chip.clear.expect("focused chips clear")),
            Some(AIChatHit::ClearSelection)
        );
        assert_eq!(hit(items[0]), Some(AIChatHit::ToggleMaximize));
        assert_eq!(hit(items[1]), Some(AIChatHit::NewChat));
        assert_eq!(hit(items[2]), Some(AIChatHit::ToggleSessionMenu));

        // The edges of the send circle belong to this density's size.
        let edge = |dx: f32| Point2D::new(layout.send.origin.x + dx, centre(layout.send).y);
        assert_eq!(panel.hit_test(rect, edge(0.5)), Some(AIChatHit::Send));
        assert_ne!(panel.hit_test(rect, edge(-0.5)), Some(AIChatHit::Send));

        // Beside the bar the canvas keeps the pointer.
        let beside = Point2D::new(rect.origin.x + 2.0, centre(items[0]).y);
        assert_eq!(panel.hit_test(rect, beside), None);
        assert!(!panel.surface_contains(rect, beside));
    }
}

#[test]
fn the_pill_is_one_line_until_the_draft_needs_more() {
    for density in ChromeDensity::ALL {
        let m = density.metrics();
        let layout_of = |text: &str| {
            let mut state = state(density);
            type_in(&mut state, text);
            let panel = AIChatPlaceholder::from_editor(&state);
            paint(&panel, m.composer_focus_width).2
        };
        for text in ["", "Wider"] {
            let layout = layout_of(text);
            assert!(!layout.stacked);
            assert_eq!(layout.card.size.y, m.composer_bar_height);
        }
        let wrapped = layout_of(LONG);
        let broken = layout_of("Wider\nand taller");
        for layout in [wrapped, broken] {
            assert!(layout.stacked);
            assert!(layout.card.size.y > m.composer_bar_height);
            assert!(layout.field.origin.y + layout.field.size.y <= layout.plus.origin.y);
        }
        // A pasted page scrolls inside the pill instead of covering the canvas.
        let six = layout_of("a\nb\nc\nd\ne\nf");
        let sixty = layout_of(&"line\n".repeat(60));
        assert_eq!(six.card.size.y, sixty.card.size.y);
    }
}

#[test]
fn a_tall_draft_scrolls_to_the_caret_and_the_arrows_walk_its_rows() {
    let mut state = state(ChromeDensity::Compact);
    type_in(&mut state, &"aaaa\n".repeat(20));
    let panel = AIChatPlaceholder::from_editor(&state);
    let (_, rect, layout) = paint(&panel, 560.0);
    let (scroll, max) = panel.input_scroll_state(rect);
    assert!(max > 0.0);
    assert_eq!(scroll, max, "the caret at the end is on show");
    let caret = panel.input_caret_rect(rect);
    assert!(
        within(caret, layout.field),
        "{caret:?} in {:?}",
        layout.field
    );

    state.chat.input.set_caret(2, 0);
    let panel = AIChatPlaceholder::from_editor(&state);
    assert_eq!(panel.input_vertical_caret_offset(rect, true), Some(7));
}

#[test]
fn blur_takes_back_the_bar_and_the_chips_cross() {
    let mut state = state(ChromeDensity::Compact);
    select(&mut state, "card");
    type_in(&mut state, "");
    let focused = paint(&AIChatPlaceholder::from_editor(&state), 420.0).2;
    assert!(matches!(focused.bar, Some(ComposerBar::Tabs { .. })));
    assert!(focused.selection.is_some_and(|chip| chip.clear.is_some()));

    state.chat.focused = false;
    let resting = paint(&AIChatPlaceholder::from_editor(&state), 420.0).2;
    assert_eq!(resting.bar, None);
    assert!(resting.selection.is_some_and(|chip| chip.clear.is_none()));

    state.selection.set.clear();
    let cleared = paint(&AIChatPlaceholder::from_editor(&state), 420.0).2;
    assert_eq!(cleared.selection, None);
}

#[test]
fn the_chip_names_what_is_selected() {
    let label = |set_up: &dyn Fn(&mut EditorState)| {
        let mut state = state(ChromeDensity::Compact);
        set_up(&mut state);
        let panel = AIChatPlaceholder::from_editor(&state);
        (
            panel.selection_chip_label().to_string(),
            panel.selected_component,
        )
    };
    assert_eq!(
        label(&|s| select(s, "card")),
        ("Start button".into(), false)
    );
    assert_eq!(label(&|s| select(s, "master")), ("Team".into(), true));
    let many = label(&|s| s.selection.set = vec![NodeId::new("card"), NodeId::new("long")]);
    assert_eq!(many, ("2 selected".into(), false));
}

#[test]
fn a_running_turn_shows_its_step_and_stops() {
    for density in ChromeDensity::ALL {
        let mut state = state(density);
        type_in(&mut state, "And the footer");
        work(&mut state);
        let panel = AIChatPlaceholder::from_editor(&state);
        let (backend, rect, layout) = paint(&panel, density.metrics().composer_focus_width);
        let Some(ComposerBar::Run { rect: bar, stop }) = layout.bar else {
            panic!("the run bar outranks the focus bar");
        };
        run(&backend, "Restyle", "the step");
        run(&backend, "Step 1 of 2", "the plan");
        assert_eq!(panel.hit_test(rect, centre(stop)), Some(AIChatHit::Stop));
        let title = Point2D::new(bar.origin.x + 30.0, centre(bar).y);
        assert_eq!(panel.hit_test(rect, title), Some(AIChatHit::ToggleMaximize));
        // As in the open chat, the pointer cannot send into a running turn;
        // the draft being written keeps the keyboard through the press.
        assert_eq!(
            panel.hit_test(rect, centre(layout.send)),
            Some(AIChatHit::FocusInput)
        );
        // The text does take a press: the send gave up focus, and the next
        // request can be written while this one runs.
        assert!(matches!(
            panel.hit_test(rect, centre(layout.field)),
            Some(AIChatHit::SelectInputText(_))
        ));
    }
}

#[test]
fn the_pointer_says_what_it_is_over() {
    let state = state(ChromeDensity::Compact);
    let panel = AIChatPlaceholder::from_editor(&state);
    let (_, rect, layout) = paint(&panel, 420.0);
    let at = |point| panel.composer_cursor_at(rect, point);
    assert_eq!(at(centre(layout.field)), Some(ComposerCursor::Text));
    assert_eq!(at(centre(layout.plus)), Some(ComposerCursor::Pointer));
    assert_eq!(at(centre(layout.model)), Some(ComposerCursor::Pointer));
    // Nothing to send yet.
    assert_eq!(at(centre(layout.send)), None);
    assert_eq!(at(Point2D::new(rect.origin.x - 5.0, rect.origin.y)), None);
}

#[test]
fn a_resting_pointer_names_the_control_once_and_then_wakes_nothing() {
    let mut state = state(ChromeDensity::Compact);
    let ui = &mut state.editor_ui;
    assert_eq!(next_deadline_ms(ui, 0), None, "idle asks for no frame");
    assert!(ui.set_chat_button_hover(None, Some(ChatFooterButton::PlusMenu), 1_000));
    let due = 1_000 + TOOLTIP_DWELL_MS;
    assert_eq!(next_deadline_ms(ui, 1_000), Some(due));
    assert!(!tooltip_due(ui, due - 1));
    assert!(tooltip_due(ui, due));
    assert_eq!(next_deadline_ms(ui, due), None);

    let panel = AIChatPlaceholder::from_editor_at(&state, due);
    let (backend, _, _) = paint(&panel, 420.0);
    run(&backend, panel.t("chat.plus.attach"), "the tooltip");

    let ui = &mut state.editor_ui;
    ui.set_chat_button_hover(Some(ChatHeaderButton::NewChat), None, due);
    assert!(tooltip_due(ui, due), "moving along the row keeps the clock");
    ui.set_chat_button_hover(None, None, due);
    assert!(!tooltip_due(ui, due + 10_000));
}

#[test]
fn the_plus_menu_reaches_the_context_panel() {
    let mut state = state(ChromeDensity::Compact);
    state.editor_ui.chat_plus_menu_open = true;
    let panel = AIChatPlaceholder::from_editor(&state);
    let (backend, rect, _) = paint(&panel, 420.0);
    let menu = panel.plus_menu_bounds(rect).expect("the menu is open");
    assert!(backend.round_fills.contains(&menu));
    let row = run(&backend, panel.t("chat.context.title"), "the context row");
    let point = Point2D::new(menu.origin.x + 40.0, row.origin.y - 4.0);
    assert_eq!(
        panel.hit_test(rect, point),
        Some(AIChatHit::ToggleContextPanel)
    );
}

#[test]
fn a_finished_turn_is_named_until_it_is_opened_or_dismissed() {
    for density in ChromeDensity::ALL {
        for (reply, shown) in [
            ("**Done**, it is blue.\n\nMore.", "Done, it is blue."),
            ("Two ways.\nWhich one?", "Which one?"),
            ("error: no key", "no key"),
        ] {
            for focused in [false, true] {
                let mut state = state(density);
                state.chat.focused = focused;
                answered(&mut state, reply);
                let panel = AIChatPlaceholder::from_editor(&state);
                let (backend, rect, layout) = paint(&panel, density.metrics().composer_width);
                let Some(ComposerBar::Reply { open, dismiss, .. }) = layout.bar else {
                    panic!("{reply:?}: no notice, focused {focused}");
                };
                let line = run(&backend, shown, "the reply");
                let at = Point2D::new(line.origin.x + 4.0, line.origin.y - 4.0);
                for point in [at, centre(open)] {
                    assert_eq!(panel.hit_test(rect, point), Some(AIChatHit::ToggleMaximize));
                }
                assert_eq!(
                    panel.hit_test(rect, centre(dismiss)),
                    Some(AIChatHit::DismissReply)
                );
            }
        }
    }
}

/// Before a remembered agent's check has run it lists no model: the button
/// names the agent instead of showing a lone chevron (#402).
#[test]
fn an_agent_without_listed_models_is_named_on_the_model_button() {
    for density in ChromeDensity::ALL {
        let mut state = state(density);
        state.chat.available_models.clear();
        let agent = state.answering_agent_name().expect("connected").to_owned();
        let panel = AIChatPlaceholder::from_editor(&state);
        assert_eq!(panel.model_name, agent);
        for width in widths(density) {
            let (_, _, layout) = paint(&panel, width);
            if width >= density.metrics().composer_width {
                assert!(layout.model_labelled, "{width}");
            }
        }
        assert!(crate::widgets::home_surface::model_chip_label(&state).contains(&agent));
    }
}
