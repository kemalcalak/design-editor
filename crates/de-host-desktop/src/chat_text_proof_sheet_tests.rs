//! Proof sheets for the chat's text sizes, the question an outside tool
//! asks, the inspector's read-only size and missing component, and the
//! smallest window (#402). Ignored because they write files; run with
//!
//!   DE_PROOF_DIR=/tmp/proof cargo test -p de-host-desktop chat_text_proof -- --ignored

use super::{host, shoot_at, H, W};
use de_editor_core::agent_permission::{DestructiveAction, PermissionPrompt};
use de_editor_core::agent_settings::AgentProvider;
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::editor_prefs::ChatTextSize;
use de_editor_core::editor_ui_state::ThemeMode;
use de_editor_core::{ChatMessage, LeftPanelTab, ModelEntry, NodeId};
use de_host_native::WidgetHostNative;
use de_i18n::Locale;

const BOARD: &str = r##"{"version":"1.0.0","children":[
 {"type":"frame","id":"home","name":"Landing","x":0,"y":0,"width":520,"height":380,
  "fill":[{"type":"solid","color":"#f6f6f4"}],
  "children":[
   {"type":"group","id":"wrap","name":"Plan row","children":[
    {"type":"rectangle","id":"a","x":40,"y":60,"width":120,"height":80,"fill":[{"type":"solid","color":"#17181c"}]},
    {"type":"rectangle","id":"b","x":180,"y":60,"width":120,"height":80,"fill":[{"type":"solid","color":"#3d6cf3"}]}]}]},
 {"type":"frame","id":"card","name":"Card","reusable":true,"x":560,"y":0,"width":120,"height":80,
  "fill":[{"type":"solid","color":"#ffffff"}]},
 {"type":"ref","id":"lost","name":"Old badge","ref":"gone","x":560,"y":140}
]}"##;

const ASKED: &str = "Make the pricing section calmer and give every plan the same height";
const REPLY: &str =
    "The three plans are **equal** now.\n\n- The cards share one height\n- `Upgrade` \
                     kept its accent\n\nShould the yearly price come first?";

fn board(theme: ThemeMode, density: ChromeDensity) -> WidgetHostNative {
    let mut h = host(theme);
    let document = jian_ops_schema::load_str(BOARD).expect("fixture").value;
    h.install_imported_state(de_editor_core::EditorState::from_document(document));
    let state = h.editor_state_mut();
    state.viewport.pan_x = 420.0;
    state.viewport.pan_y = 150.0;
    let ui = &mut state.editor_ui;
    ui.home.hide();
    ui.agent_settings_open = false;
    ui.theme_mode = theme;
    ui.set_chrome_density(density);
    ui.sidebar_open = false;
    ui.agent_settings.connected[AgentProvider::ClaudeCode.index()] = true;
    let model = ModelEntry::new(AgentProvider::ClaudeCode, "claude-opus-5-6", "Opus 5.6");
    state.chat.discovered_models = vec![model];
    state.rebuild_chat_models();
    state.chat.available_models = state.chat.discovered_models.clone();
    state.chat.selected_model = 0;
    h
}

fn talk(h: &mut WidgetHostNative) {
    let state = h.editor_state_mut();
    state.chat.messages.push(ChatMessage::user(ASKED));
    state.chat.messages.push(ChatMessage::assistant(REPLY));
    state
        .chat
        .set_input_text("Yes, and keep the footer as it is for now, please");
    state.chat.focus_input_at_end(0);
}

fn dock(h: &mut WidgetHostNative) {
    let ui = &mut h.editor_state_mut().editor_ui;
    ui.sidebar_open = true;
    ui.slides_panel.tab = LeftPanelTab::Chat;
}

fn ask(h: &mut WidgetHostNative) {
    let args = r#"{"repo":"studio/site","title":"Pricing is hard to compare","body":"The three plans have different heights, so the row reads as three blocks.","labels":["design","pricing"]}"#;
    let action = DestructiveAction::ExternalTool;
    let tool = "mcp__github__create_issue";
    let state = h.editor_state_mut();
    let prompt = PermissionPrompt::new(state, 1, tool, action, args);
    state.chat.permission_prompt = Some(prompt);
}

#[test]
#[ignore]
fn chat_text_proof_sheets() {
    for (theme, suffix) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
        for density in ChromeDensity::ALL {
            let tail = format!("{}-{suffix}", density.id());
            for size in ChatTextSize::ALL {
                let mut h = board(theme, density);
                h.editor_state_mut().editor_ui.prefs.chat_text_size = size;
                talk(&mut h);
                let name = format!("{}-{tail}", size.id());
                shoot_at(&mut h, &format!("composer-{name}"), W, H);
                dock(&mut h);
                shoot_at(&mut h, &format!("agent-tab-{name}"), W, H);
            }
            let mut h = board(theme, density);
            ask(&mut h);
            shoot_at(&mut h, &format!("ask-composer-{tail}"), W, H);
            dock(&mut h);
            shoot_at(&mut h, &format!("ask-agent-tab-{tail}"), W, H);
            for locale in [Locale::Ru, Locale::De, Locale::ZhCn, Locale::Tr] {
                h.editor_state_mut().editor_ui.locale = locale;
                shoot_at(&mut h, &format!("ask-agent-tab-{locale:?}-{tail}"), W, H);
            }
            // A long path, and the card for the pointer resting on it.
            for docked in [false, true] {
                let mut h = board(theme, density);
                let path = format!("/Users/me/{}secrets.env", "projects/".repeat(12));
                let args = format!(r#"{{"path":"{path}","content":"TOKEN=1","overwrite":true}}"#);
                let action = DestructiveAction::ExternalTool;
                let state = h.editor_state_mut();
                let prompt =
                    PermissionPrompt::new(state, 1, "mcp__files__write_file", action, &args);
                state.chat.permission_prompt = Some(prompt);
                if docked {
                    dock(&mut h);
                }
                let place = if docked { "agent-tab" } else { "composer" };
                shoot_at(&mut h, &format!("ask-path-{place}-{tail}"), W, H);
                let hover = Some(de_editor_core::ChatFooterButton::Permission);
                let now = h.now_ms();
                let ui = &mut h.editor_state_mut().editor_ui;
                ui.set_chat_button_hover(None, hover, now);
                h.set_now_ms(now + 2_000);
                shoot_at(&mut h, &format!("ask-path-hover-{place}-{tail}"), W, H);
            }
            for id in ["wrap", "lost"] {
                let mut h = board(theme, density);
                h.editor_state_mut().set_single_selection(NodeId::new(id));
                shoot_at(&mut h, &format!("inspector-{id}-{tail}"), W, H);
            }
            let mut h = board(theme, density);
            shoot_at(&mut h, &format!("small-{tail}"), 640.0, 400.0);
            h.editor_state_mut().editor_ui.sidebar_open = true;
            shoot_at(&mut h, &format!("small-panel-{tail}"), 640.0, 400.0);
        }
    }
}
