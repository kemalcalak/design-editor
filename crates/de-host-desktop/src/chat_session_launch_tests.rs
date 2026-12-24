//! Unit tests for `chat_session_launch` — sibling file per the
//! 800-line-per-file ceiling (mirrors `chat_session_launch_selection_tests.rs`).

use super::*;
use de_editor_core::{
    pen_node_ext::PenNodeExt, AgentProvider, BuiltinAgentConfig, BuiltinAgentKind,
    BuiltinAgentPresetKey, ModelEntry,
};

fn frame(
    id: &str,
    name: &str,
    children: Vec<jian_ops_schema::node::PenNode>,
) -> jian_ops_schema::node::PenNode {
    let mut node: jian_ops_schema::node::PenNode = serde_json::from_value(serde_json::json!({
        "type": "frame",
        "id": id,
        "name": name,
        "width": 390,
        "height": 120,
        "children": []
    }))
    .expect("frame fixture");
    if let Some(kids) = node.children_mut() {
        *kids = children;
    }
    node
}

#[test]
fn clear_fresh_starter_frame_bumps_document_revision() {
    let mut state = EditorState::new();
    // Install the exact blank starter frame the design classifier
    // recognizes (id "n10", name "Frame", 1200x800, white fill).
    let starter: jian_ops_schema::node::PenNode = serde_json::from_value(serde_json::json!({
        "type": "frame",
        "id": "n10",
        "name": "Frame",
        "x": 0,
        "y": 0,
        "width": 1200,
        "height": 800,
        "fill": [{ "type": "solid", "color": "#ffffff" }],
        "children": []
    }))
    .expect("starter frame fixture");
    state.active_children_mut().clear();
    state.active_children_mut().push(starter);
    let revision_before = state.document_revision();

    assert!(
        clear_fresh_starter_frame_for_design(&mut state),
        "the blank starter frame must be recognized and cleared"
    );
    assert!(
        state.active_children().is_empty(),
        "the starter Frame row must be gone after the clear"
    );
    // Regression: the raw `active_children_mut().clear()` must bump the
    // revision, or the layer-panel row cache (keyed on
    // `document_revision()`) keeps painting the deleted "Frame" row.
    assert_ne!(
        state.document_revision(),
        revision_before,
        "clearing the starter frame must advance document_revision"
    );
}

#[test]
fn stash_design_request_for_retry_writes_json_onto_the_last_message() {
    let mut host = WidgetHostNative::new();
    host.editor_state_mut()
        .chat
        .messages
        .push(de_editor_core::ChatMessage::assistant_streaming());
    let request = de_orchestrator::DesignRequest {
        prompt: "design a login page".into(),
        model: None,
        provider: None,
        design_md: None,
        concurrency: 1,
        continuation_context: None,
        append_context: None,
        validation_enabled: true,
        visual_ref_enabled: false,
        pinned_style_guide: None,
        reference_skeleton: None,
    };

    stash_design_request_for_retry(&mut host, &request);

    let json = host
        .editor_state()
        .chat
        .messages
        .last()
        .unwrap()
        .design_request_json_for_retry
        .clone()
        .expect("request must be persisted");
    let restored: de_orchestrator::DesignRequest =
        serde_json::from_str(&json).expect("must round-trip");
    assert_eq!(restored.prompt, "design a login page");
}

#[test]
fn design_launch_preparation_captures_acp_tier_before_detaching_chat() {
    let mut host = WidgetHostNative::new();
    host.editor_state_mut().chat.available_models =
        vec![ModelEntry::acp("custom/vendor", "Custom ACP")];
    host.editor_state_mut().chat.selected_model = 0;
    let expected_revision = host.editor_state().document_revision();
    let expected_root_count = host.editor_state().active_children().len();

    let (request, initial_state) =
        prepare_design_request_and_snapshot(&mut host, "draw a dashboard".into(), None);

    assert_eq!(request.model.as_deref(), Some("acp:custom/vendor"));
    assert_eq!(
        de_orchestrator::resolve_model_profile(request.model.as_deref().unwrap()).tier,
        de_orchestrator::ModelTier::Basic
    );
    assert!(
        initial_state.chat.selected_model_entry().is_none(),
        "the worker snapshot must stay narrowed"
    );
    assert_eq!(initial_state.document_revision(), expected_revision);
    assert_eq!(initial_state.active_children().len(), expected_root_count);
    assert_eq!(
        host.editor_state()
            .chat
            .selected_model_entry()
            .and_then(ModelEntry::acp_agent_id),
        Some("custom/vendor"),
        "snapshot preparation must restore the live chat selection"
    );
}

#[test]
fn design_launch_preparation_captures_builtin_model_before_detaching_chat() {
    let mut host = WidgetHostNative::new();
    host.editor_state_mut()
        .editor_ui
        .agent_settings
        .builtin_agents
        .push(BuiltinAgentConfig {
            id: "builtin-1".into(),
            preset: BuiltinAgentPresetKey::Custom,
            display_name: "MiniMax".into(),
            kind: BuiltinAgentKind::OpenAiCompat,
            api_key: "sk-test".into(),
            // Both rows are explicitly saved; the active tab selects the
            // second one and must win for this turn.
            models: vec!["MiniMax-M2.7".into(), "MiniMax-M3".into()],
            base_url: "http://localhost:9".into(),
            enabled: true,
        });
    host.editor_state_mut().chat.available_models = vec![ModelEntry::builtin(
        AgentProvider::ClaudeCode,
        "builtin-1",
        "builtin:builtin-1:MiniMax-M3",
        "MiniMax M3",
    )];
    host.editor_state_mut().chat.selected_model = 0;

    let (request, initial_state) =
        prepare_design_request_and_snapshot(&mut host, "draw a dashboard".into(), None);

    assert_eq!(request.model.as_deref(), Some("MiniMax-M3"));
    assert_eq!(
        de_orchestrator::resolve_model_profile(request.model.as_deref().unwrap()).tier,
        de_orchestrator::ModelTier::Full
    );
    assert!(
        initial_state.chat.selected_model_entry().is_none(),
        "the worker snapshot must stay narrowed"
    );
    assert_eq!(
        host.editor_state()
            .chat
            .selected_model_entry()
            .and_then(|entry| entry.builtin_provider_id.as_deref()),
        Some("builtin-1"),
        "snapshot preparation must restore the live builtin selection"
    );
}

#[test]
fn selected_builtin_config_is_narrowed_to_the_saved_tab_model() {
    let mut state = EditorState::new();
    state
        .editor_ui
        .agent_settings
        .builtin_agents
        .push(BuiltinAgentConfig {
            id: "builtin-1".into(),
            preset: BuiltinAgentPresetKey::Custom,
            display_name: "MiniMax".into(),
            kind: BuiltinAgentKind::OpenAiCompat,
            api_key: "sk-test".into(),
            models: vec!["persisted-fallback".into(), "active-tab-model".into()],
            base_url: "http://localhost:9".into(),
            enabled: true,
        });
    state.chat.available_models = vec![ModelEntry::builtin(
        AgentProvider::ClaudeCode,
        "builtin-1",
        "builtin:builtin-1:active-tab-model",
        "Active tab model",
    )];
    state.chat.selected_model = 0;
    let entry = state
        .chat
        .selected_model_entry()
        .expect("selected model entry");
    let config = providers::selected_builtin_agent_config(&state, entry)
        .expect("selected builtin resolves a provider config");

    assert_eq!(config.models, ["active-tab-model"]);
    assert_eq!(
        state.editor_ui.agent_settings.builtin_agents[0].models,
        ["persisted-fallback", "active-tab-model"],
        "routing must narrow a clone, never mutate persisted settings"
    );
}

#[test]
fn stale_builtin_row_cannot_override_current_provider_credentials() {
    let mut state = EditorState::new();
    state
        .editor_ui
        .agent_settings
        .builtin_agents
        .push(BuiltinAgentConfig {
            id: "builtin-1".into(),
            preset: BuiltinAgentPresetKey::Custom,
            display_name: "Provider".into(),
            kind: BuiltinAgentKind::OpenAiCompat,
            api_key: "sk-new".into(),
            models: vec!["current-model".into()],
            base_url: "http://localhost:9".into(),
            enabled: true,
        });
    let stale = ModelEntry::builtin(
        AgentProvider::ClaudeCode,
        "builtin-1",
        "builtin:builtin-1:old-private-model",
        "Old private model",
    );

    assert!(providers::selected_builtin_agent_config(&state, &stale).is_none());
}

/// Regression lock for a real bug a user hit: the CLI-standard route
/// (`launch_cli_standard_turn`, reached whenever no builtin/ACP model is
/// selected — the common case) never stashed `design_request_json_for_retry`
/// onto the turn's bubble, so the manual "Retry" button always failed with
/// "nothing to retry" even though the row's icon painted correctly. Only
/// the synchronous portion of the launch is observable here without either
/// mocking provider construction or spawning a real CLI subprocess — that's
/// exactly where the stash must happen (before the worker thread moves the
/// request away), so it's exactly what this test needs to prove.
#[test]
fn orchestrator_launch_route_bypasses_the_design_loop_even_when_the_gate_says_yes() {
    let _guard = crate::agent_indicator_test_lock::LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    de_editor_core::agent_indicators::clear();

    let mut host = WidgetHostNative::new();
    // A ready builtin provider with its model row selected: the turn is
    // builtin-routed (the design-intent branch below `is_builtin_or_acp`)
    // AND loop-eligible — the experimental flag forces the loop gate on.
    host.editor_state_mut()
        .editor_ui
        .agent_settings
        .builtin_agents
        .push(BuiltinAgentConfig {
            id: "builtin-1".into(),
            preset: BuiltinAgentPresetKey::Custom,
            display_name: "MiniMax".into(),
            kind: BuiltinAgentKind::OpenAiCompat,
            api_key: "sk-test".into(),
            models: vec!["MiniMax-M3".into()],
            base_url: "http://localhost:9".into(),
            enabled: true,
        });
    host.editor_state_mut().chat.available_models = vec![ModelEntry::builtin(
        AgentProvider::ClaudeCode,
        "builtin-1",
        "builtin:builtin-1:MiniMax-M3",
        "MiniMax M3",
    )];
    host.editor_state_mut().chat.selected_model = 0;
    host.editor_state_mut()
        .editor_ui
        .agent_settings
        .experimental_features_enabled = true;
    host.editor_state_mut()
        .chat
        .set_input_text("design a login page");

    host.editor_state_mut().chat.launch_route = de_editor_core::LaunchRoute::Orchestrator;
    assert!(host.editor_state_mut().chat.begin_send());
    let mut current_chat = None;
    let mut current_design = None;
    assert!(launch_if_pending(
        &mut host,
        &mut current_chat,
        &mut current_design
    ));
    assert!(
        current_design.is_some(),
        "the pinned route must land on the orchestrator design session"
    );
    assert!(current_chat.is_none());
    assert_eq!(
        host.editor_state().chat.launch_route,
        de_editor_core::LaunchRoute::Auto,
        "draining the send must consume the route back to Auto"
    );

    de_editor_core::agent_indicators::clear();
}

#[test]
fn auto_launch_route_still_takes_the_design_loop_when_the_gate_says_yes() {
    let _guard = crate::agent_indicator_test_lock::LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    de_editor_core::agent_indicators::clear();

    let mut host = WidgetHostNative::new();
    host.editor_state_mut()
        .editor_ui
        .agent_settings
        .builtin_agents
        .push(BuiltinAgentConfig {
            id: "builtin-1".into(),
            preset: BuiltinAgentPresetKey::Custom,
            display_name: "MiniMax".into(),
            kind: BuiltinAgentKind::OpenAiCompat,
            api_key: "sk-test".into(),
            models: vec!["MiniMax-M3".into()],
            base_url: "http://localhost:9".into(),
            enabled: true,
        });
    host.editor_state_mut().chat.available_models = vec![ModelEntry::builtin(
        AgentProvider::ClaudeCode,
        "builtin-1",
        "builtin:builtin-1:MiniMax-M3",
        "MiniMax M3",
    )];
    host.editor_state_mut().chat.selected_model = 0;
    host.editor_state_mut()
        .editor_ui
        .agent_settings
        .experimental_features_enabled = true;
    host.editor_state_mut()
        .chat
        .set_input_text("design a login page");

    assert!(host.editor_state_mut().chat.begin_send());
    let mut current_chat = None;
    let mut current_design = None;
    assert!(launch_if_pending(
        &mut host,
        &mut current_chat,
        &mut current_design
    ));
    assert!(
        current_chat.is_some() && current_design.is_none(),
        "the default Auto route keeps the design-agent loop"
    );

    de_editor_core::agent_indicators::clear();
}

#[test]
fn launch_if_pending_stashes_the_design_request_on_the_cli_standard_route() {
    // `launch_cli_standard_turn` (reached below) unconditionally calls
    // `agent_indicators::begin()` on THIS thread before it ever spawns its
    // worker (chat_session_launch.rs's indicator_epoch setup) — that's a
    // write to the same process-global registry every other design-turn
    // test in this binary guards with this lock. Without it, this test's
    // `begin()` can land between another (locked) test's own `begin()` and
    // its first `add_frame`, silently bumping `active_epoch()` out from
    // under it and starving that test's frame-populated assertion — see
    // `chat_intent_host_tests::cli_new_design_populates_frame_indicators_the_canvas_scan_gates_on`.
    let _guard = crate::agent_indicator_test_lock::LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    de_editor_core::agent_indicators::clear();

    let mut host = WidgetHostNative::new();
    // No builtin/ACP model selected (the default) — `is_builtin_or_acp` is
    // false, so `launch_if_pending` routes into `launch_cli_standard_turn`
    // regardless of what the prompt says (that route does its OWN async
    // classification on the worker thread).
    host.editor_state_mut()
        .chat
        .set_input_text("design a login page");
    assert!(host.editor_state_mut().chat.begin_send());
    let mut current_chat = None;
    let mut current_design = None;

    let launched = launch_if_pending(&mut host, &mut current_chat, &mut current_design);

    assert!(
        launched,
        "the default CLI-backed provider must launch a turn"
    );
    let msg = host
        .editor_state()
        .chat
        .messages
        .last()
        .expect("begin_send pushed the assistant bubble");
    let json = msg
        .design_request_json_for_retry
        .as_deref()
        .expect("the CLI-standard route must stash the request too");
    let restored: de_orchestrator::DesignRequest =
        serde_json::from_str(json).expect("must round-trip");
    assert_eq!(restored.prompt, "design a login page");

    de_editor_core::agent_indicators::clear();
}

#[test]
fn builtin_design_keyword_with_existing_target_prefers_modify_route() {
    let mut state = EditorState::new();
    state.active_children_mut().clear();
    state.active_children_mut().push(frame(
        "screen",
        "Food App Home",
        vec![frame("popular-card", "Bella Napoli Pizzeria", Vec::new())],
    ));
    state.set_single_selection(de_editor_core::NodeId::new("popular-card"));

    assert!(
            should_launch_direct_modify(&state, "修改成饺子"),
            "selected existing design + modify wording should update in place, not start a new orchestrator design"
        );
}

/// A host with one selected API-key model.
fn host_with_builtin(kind: BuiltinAgentKind, base_url: &str, model: &str) -> WidgetHostNative {
    let mut host = WidgetHostNative::new();
    let state = host.editor_state_mut();
    state
        .editor_ui
        .agent_settings
        .builtin_agents
        .push(BuiltinAgentConfig {
            id: "builtin-1".into(),
            preset: BuiltinAgentPresetKey::Custom,
            display_name: "Provider".into(),
            kind,
            api_key: "sk-test".into(),
            models: vec![model.into()],
            base_url: base_url.into(),
            enabled: true,
        });
    state.chat.available_models = vec![ModelEntry::builtin(
        AgentProvider::ClaudeCode,
        "builtin-1",
        format!("builtin:builtin-1:{model}"),
        model,
    )];
    state.chat.selected_model = 0;
    host
}

/// Answer every request on a loopback port with one short metered reply.
fn serve_metered_replies() -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let addr = listener.local_addr().expect("local addr");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut seen = Vec::new();
            let mut chunk = [0_u8; 4096];
            loop {
                let n = stream.read(&mut chunk).unwrap_or(0);
                seen.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&seen).to_ascii_lowercase();
                let whole = text.split_once("\r\n\r\n").is_some_and(|(head, _)| {
                    let body = head
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:"))
                        .and_then(|len| len.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    seen.len() >= head.len() + 4 + body
                });
                if n == 0 || whole {
                    break;
                }
            }
            let body = concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"done\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1200,\"completion_tokens\":34}}\n\n",
                "data: [DONE]\n\n",
            );
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    format!("http://{addr}/v1")
}

#[test]
fn a_direct_modify_turn_shows_its_api_key_models_usage_on_the_reply() {
    let base_url = serve_metered_replies();
    let mut host = host_with_builtin(BuiltinAgentKind::OpenAiCompat, &base_url, "test-model");
    let state = host.editor_state_mut();
    state.active_children_mut().clear();
    state.active_children_mut().push(frame(
        "screen",
        "Food App Home",
        vec![frame("popular-card", "Bella Napoli Pizzeria", Vec::new())],
    ));
    state.set_single_selection(de_editor_core::NodeId::new("popular-card"));
    let prompt = "修改成饺子";
    assert!(should_launch_direct_modify(state, prompt));
    state.chat.set_input_text(prompt);
    assert!(state.chat.begin_send());

    let (mut chat, mut design) = (None, None);
    assert!(launch_if_pending(&mut host, &mut chat, &mut design));
    assert!(design.is_none(), "the direct modify route starts no design");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while chat.is_some() && std::time::Instant::now() < deadline {
        super::super::pump(&mut host, &mut chat, None, None, (1200.0, 800.0));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(chat.is_none(), "the turn ends");
    let reply = host.editor_state().chat.messages.last().unwrap();
    let usage = reply.usage.expect("the reply carries its usage");
    // The reply drew nothing, so the turn asks once more: both count.
    assert_eq!(usage.tokens.input_tokens, Some(2 * 1200));
    assert_eq!(usage.tokens.output_tokens, Some(2 * 34));
    assert_eq!(usage.cost_usd(), None, "no price for this endpoint");
}

#[test]
fn a_direct_modify_turn_is_priced_like_a_chat_turn() {
    let model = "claude-opus-5-5";
    for (base_url, priced) in [
        ("https://api.anthropic.com", true),
        ("https://gateway.example.test", false),
    ] {
        let host = host_with_builtin(BuiltinAgentKind::Anthropic, base_url, model);
        let (_, meter) = providers::direct_modify_provider(&host).expect("ready provider");
        meter.record(de_ai::chat_usage::TokenUsage {
            input_tokens: Some(1_000),
            output_tokens: Some(10),
            ..Default::default()
        });
        assert_eq!(meter.total_cost_usd().is_some(), priced, "{base_url}");
    }
}
