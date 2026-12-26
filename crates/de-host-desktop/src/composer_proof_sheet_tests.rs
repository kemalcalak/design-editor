//! Proof sheets for the composer over the canvas (#402): its states in both
//! densities and themes, and one sheet of all 15 locales per density.
//! Ignored by default because they write files; run with
//!
//!   DE_PROOF_DIR=/tmp/proof cargo test -p de-host-desktop composer_proof -- --ignored

use super::{host, painted, save, shoot_at, DPI, H, W};
use de_editor_core::agent_permission::{DestructiveAction, PermissionPrompt};
use de_editor_core::agent_settings::AgentProvider;
use de_editor_core::chat::ChatAttachment;
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::editor_ui_state::ThemeMode;
use de_editor_core::{
    ChatActivity, ChatActivityStatus, ChatMessage, LeftPanelTab, ModelEntry, NodeId,
};
use de_host_native::WidgetHostNative;
use de_i18n::Locale;

const BOARD: &str = r##"{"version":"1.0.0","children":[
 {"type":"frame","id":"home","name":"Landing / Home","x":0,"y":0,"width":600,"height":440,
  "fill":[{"type":"solid","color":"#f6f6f4"}],
  "children":[
   {"type":"text","id":"title","name":"Title","x":48,"y":44,"content":"Plan your week in one view","fontSize":30,
    "fontWeight":800,"fill":[{"type":"solid","color":"#17181c"}]},
   {"type":"frame","id":"start","name":"Start button","x":48,"y":122,"width":94,"height":36,"cornerRadius":8,
    "fill":[{"type":"solid","color":"#17181c"}]}]},
 {"type":"frame","id":"master","name":"Team","reusable":true,"x":700,"y":0,"width":120,"height":80,
  "fill":[{"type":"solid","color":"#ffffff"}]}
]}"##;

const STYLE: &str = "\
---
name: Dimension
---

## Tokens — Colors

| Name | Value | Token | Role |
| --- | --- | --- | --- |
| Void | `#0a0a0a` | `--void` | Primary page background, base surface |
| Bone | `#ededed` | `--bone` | Primary readable text on dark surfaces |
| Signal | `#ff5a36` | `--signal` | Accent for primary actions |
";

const LONG: &str = "Make it larger, keep the padding and use the ink colour for the label, then \
                    line the three plan cards up with it so the row reads as one block.";

fn board(theme: ThemeMode, density: ChromeDensity, locale: Locale) -> WidgetHostNative {
    let mut h = host(theme);
    let document = jian_ops_schema::load_str(BOARD)
        .expect("proof fixture parses")
        .value;
    h.install_imported_state(de_editor_core::EditorState::from_document(document));
    let state = h.editor_state_mut();
    state.viewport.pan_x = 420.0;
    state.viewport.pan_y = 150.0;
    let ui = &mut state.editor_ui;
    ui.home.hide();
    ui.agent_settings_open = false;
    ui.theme_mode = theme;
    ui.locale = locale;
    ui.set_chrome_density(density);
    ui.sidebar_open = false;
    ui.agent_settings.connected[AgentProvider::ClaudeCode.index()] = true;
    state.chat.discovered_models = vec![ModelEntry::new(
        AgentProvider::ClaudeCode,
        "claude-opus-5-6",
        "Opus 5.6",
    )];
    state.rebuild_chat_models();
    state.chat.available_models = state.chat.discovered_models.clone();
    state.chat.selected_model = 0;
    h
}

fn select(h: &mut WidgetHostNative, id: &str) {
    h.editor_state_mut().set_single_selection(NodeId::new(id));
}

fn type_in(h: &mut WidgetHostNative, text: &str) {
    let chat = &mut h.editor_state_mut().chat;
    chat.set_input_text(text);
    chat.focus_input_at_end(0);
}

/// A staged file, a pinned style, a selection and a permission question.
fn extras(h: &mut WidgetHostNative) {
    select(h, "start");
    let state = h.editor_state_mut();
    let prompt = PermissionPrompt::new(
        state,
        1,
        "delete_node",
        DestructiveAction::DeleteLayer,
        r#"{"nodeId":"start"}"#,
    );
    state.chat.permission_prompt = Some(prompt);
    state.chat.pending_attachments.push(ChatAttachment {
        name: "team-photo.png".into(),
        media_type: "image/png".into(),
        data: vec![0; 64],
    });
    let style = de_ai_skills::style_guide::import_design_md(STYLE, "style.md").expect("imports");
    state.editor_ui.pinned_style_guide = Some(style.id.clone());
}

/// A turn with a real plan: one step done, one running, three to go.
fn work(h: &mut WidgetHostNative) {
    let mut reply = ChatMessage::assistant("Restyling the hero.");
    reply.streaming = true;
    let step = |title: &str, detail: Option<&str>, status| ChatActivity {
        id: title.into(),
        title: title.into(),
        detail: detail.map(str::to_owned),
        status,
        content_offset: None,
    };
    reply.activities = vec![
        step("Read the board", None, ChatActivityStatus::Done),
        step("Pick the palette", None, ChatActivityStatus::Done),
        step(
            "Restyling the hero",
            Some("type sizes"),
            ChatActivityStatus::Running,
        ),
        step("Align the cards", None, ChatActivityStatus::Pending),
        step("Check the layout", None, ChatActivityStatus::Pending),
    ];
    let chat = &mut h.editor_state_mut().chat;
    chat.messages
        .push(ChatMessage::user("Make the hero bolder"));
    chat.messages.push(reply);
}

const ANSWER: &str =
    "The hero is **bolder** now, and the three plan cards line up with it.\n\nI kept the padding.";
const QUESTION: &str = "I can do this two ways.\nShould the button stay black or take the accent?";
const ERROR: &str = "error: The provider refused the key (401). Check it in Settings.";

/// Send from the pill, and end the turn with `reply` when there is one.
fn sent(h: &mut WidgetHostNative, reply: Option<&str>) {
    type_in(h, "Make the hero bolder");
    assert!(h.apply_send());
    if let Some(reply) = reply {
        let chat = &mut h.editor_state_mut().chat;
        chat.pending_send = None;
        let last = chat.messages.last_mut().expect("a reply bubble");
        last.content = reply.into();
        last.streaming = false;
    }
}

#[test]
#[ignore]
fn composer_proof_sheets() {
    for density in ChromeDensity::ALL {
        for (theme, suffix) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
            let shoot = |name: &str, w: f32, h: f32, set_up: &dyn Fn(&mut WidgetHostNative)| {
                let mut board = board(theme, density, Locale::EnUs);
                set_up(&mut board);
                let file = format!("{name}-{}-{suffix}", density.id());
                shoot_at(&mut board, &file, w, h);
            };
            shoot("idle", W, H, &|_| {});
            shoot("selection", W, H, &|h| select(h, "start"));
            shoot("component", W, H, &|h| select(h, "master"));
            shoot("typing", W, H, &|h| {
                select(h, "start");
                type_in(h, "Make it larger, keep the padding");
            });
            shoot("multiline", W, H, &|h| {
                select(h, "start");
                type_in(h, LONG);
            });
            shoot("working", W, H, &work);
            // A request sent from the pill, right away and as it ended.
            shoot("sent", W, H, &|h| sent(h, None));
            shoot("answer", W, H, &|h| sent(h, Some(ANSWER)));
            shoot("question", W, H, &|h| sent(h, Some(QUESTION)));
            shoot("error", W, H, &|h| sent(h, Some(ERROR)));
            shoot("error-focused", W, H, &|h| {
                sent(h, Some(ERROR));
                type_in(h, "Try again");
            });
            shoot("narrow-answer", 640.0, 400.0, &|h| sent(h, Some(ANSWER)));
            shoot("no-model", W, H, &|h| {
                let state = h.editor_state_mut();
                state.editor_ui.agent_settings.connected = Default::default();
                state.chat.discovered_models.clear();
                state.rebuild_chat_models();
            });
            // What the design does not draw but the composer still carries.
            shoot("extras", W, H, &|h| {
                extras(h);
                type_in(h, "Use this photo");
            });
            shoot("extras-resting", W, H, &extras);
            shoot("plus-menu", W, H, &|h| {
                h.editor_state_mut().editor_ui.chat_plus_menu_open = true;
            });
            shoot("model-picker", W, H, &|h| {
                h.editor_state_mut().editor_ui.chat_model_picker.open = true;
            });
            let both_cards = |h: &mut WidgetHostNative| {
                select(h, "start");
                let ui = &mut h.editor_state_mut().editor_ui;
                ui.sidebar_open = true;
                ui.slides_panel.tab = LeftPanelTab::Layers;
            };
            shoot("both-cards", W, H, &both_cards);
            shoot("both-cards-1100", 1100.0, 700.0, &|h| {
                both_cards(h);
                type_in(h, "Make it larger, keep the padding");
            });
            shoot("narrow", 640.0, 400.0, &|h| {
                type_in(h, "Make it larger, keep the padding");
            });
            shoot("narrow-working", 640.0, 400.0, &work);
        }
        locale_sheet(density);
    }
}

/// The bottom of the window in every locale: idle, a selection, focused,
/// working and answered, one column each.
fn locale_sheet(density: ChromeDensity) {
    const CELL_W: f32 = 680.0;
    const CELL_H: f32 = 108.0;
    let states: [&dyn Fn(&mut WidgetHostNative); 6] = [
        &|_| {},
        &|h| {
            let state = h.editor_state_mut();
            state.editor_ui.agent_settings.connected = Default::default();
            state.chat.discovered_models.clear();
            state.rebuild_chat_models();
        },
        &|h| select(h, "start"),
        &|h| {
            select(h, "start");
            type_in(h, "");
        },
        &work,
        &|h| sent(h, Some(ANSWER)),
    ];
    let size = (
        (CELL_W * DPI) as i32 * states.len() as i32,
        (CELL_H * DPI) as i32 * Locale::ALL.len() as i32,
    );
    let mut sheet = skia_safe::surfaces::raster_n32_premul(size).expect("raster surface");
    for (row, locale) in Locale::ALL.into_iter().enumerate() {
        for (column, set_up) in states.iter().enumerate() {
            let mut h = board(ThemeMode::Dark, density, locale);
            set_up(&mut h);
            let window = painted(&mut h, W, H).image_snapshot();
            let from = skia_safe::Rect::from_xywh(
                (W - CELL_W) / 2.0 * DPI,
                (H - CELL_H) * DPI,
                CELL_W * DPI,
                CELL_H * DPI,
            );
            let to = skia_safe::Rect::from_xywh(
                column as f32 * CELL_W * DPI,
                row as f32 * CELL_H * DPI,
                CELL_W * DPI,
                CELL_H * DPI,
            );
            sheet.canvas().draw_image_rect(
                &window,
                Some((&from, skia_safe::canvas::SrcRectConstraint::Strict)),
                to,
                &skia_safe::Paint::default(),
            );
        }
    }
    save(&mut sheet, &format!("locales-{}", density.id()));
}
