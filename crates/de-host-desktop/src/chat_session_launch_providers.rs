//! `ChatProvider` construction + selection for the chat launch path —
//! agent-index and selected-model resolution, the built-in provider's
//! canvas-tool wiring, and ACP config translation. Carved out of the
//! `chat_session_launch.rs` spine to keep it under the 800-line cap;
//! pure code motion.

use std::sync::mpsc::Receiver;
use std::sync::Arc;

use de_ai::chat_provider::{ChatProvider, CliName};
use de_ai::chat_usage::UsageMeter;
use de_editor_core::{BuiltinAgentConfig, EditorState, ModelEntry};
use de_host_native::WidgetHostNative;

use crate::chat_acp::AcpProvider;
use de_host_services::chat_builtin_http::ConfiguredBuiltinProvider;
use de_host_services::chat_canvas_tools::{chat_tool_channel, chat_tool_defs, ChatToolRequest};
use de_host_services::chat_claude::ClaudeCodeProvider;
use de_host_services::chat_copilot::CopilotProvider;
use de_host_services::chat_http_server::OpenCodeProvider;
use de_host_services::chat_subprocess::SubprocessProvider;

/// Build the `ChatProvider` for an agent index (into
/// `AgentProvider::ALL`: 0 ClaudeCode, 1 CodexCli, 2 OpenCode,
/// 3 GithubCopilot, 4 Antigravity, 5 GrokBuild, 6 DeepSeekHarness). Claude Code uses its
/// dedicated SDK adapter; Codex uses the subprocess transport; Copilot
/// rides the official SDK; OpenCode chats over its local HTTP server
/// (`chat_http_server.rs`); DeepSeek Harness is a one-shot subprocess
/// bridge (`chat_subprocess_dsh.rs`).
///
/// `chat_session` selects the chat-panel constructors. Claude Code and Copilot
/// both receive multi-turn context through the owning tab's `ChatRequest`
/// history; neither keeps process-global resume state. The design / codegen
/// paths pass `false`, so their sub-requests stay independent from chat-panel
/// context. OpenCode opens a fresh server session per turn (TS parity:
/// `streamViaOpenCode` never resumes), so it has no chat/non-chat split.
///
/// `usage` is the chat turn's meter; Antigravity, Grok Build and DeepSeek
/// Harness report nothing to put in it (`de_host_services::chat_cli_usage`).
fn provider_for_agent(
    agent_idx: usize,
    chat_session: bool,
    usage: Option<&Arc<UsageMeter>>,
) -> Option<Box<dyn ChatProvider>> {
    /// Hand `provider` the turn's meter, when there is one.
    macro_rules! metered {
        ($provider:expr) => {{
            let provider = $provider;
            Box::new(match usage {
                Some(meter) => provider.with_usage_meter(Arc::clone(meter)),
                None => provider,
            }) as Box<dyn ChatProvider>
        }};
    }

    match agent_idx {
        0 => Some(metered!(if chat_session {
            ClaudeCodeProvider::for_chat()
        } else {
            ClaudeCodeProvider::new()
        })),
        1 => SubprocessProvider::for_cli(CliName::Codex).map(|provider| metered!(provider)),
        2 => Some(metered!(OpenCodeProvider::new())),
        3 => Some(metered!(if chat_session {
            CopilotProvider::for_chat()
        } else {
            CopilotProvider::new()
        })),
        4 => subprocess_provider(CliName::Antigravity, chat_session),
        5 => subprocess_provider(CliName::GrokBuild, chat_session),
        6 => subprocess_provider(CliName::Dsh, chat_session),
        _ => None,
    }
}

fn subprocess_provider(cli: CliName, chat: bool) -> Option<Box<dyn ChatProvider>> {
    let provider = if chat {
        SubprocessProvider::for_cli(cli)
    } else {
        SubprocessProvider::for_cli_generation(cli)
    };
    provider.map(|p| Box::new(p) as Box<dyn ChatProvider>)
}

/// Provider for non-chat consumers (design orchestrator LLM, codegen)
/// — session-untracked so their requests stay out of the user's chat
/// conversation.
pub(crate) fn provider_for_selected_model(
    host: &WidgetHostNative,
) -> Option<Box<dyn ChatProvider>> {
    provider_for_selected_model_impl(host, false, None)
}

/// Provider for the chat panel's own turns. Claude Code and Copilot both keep
/// context isolated per request/tab through `ChatRequest` history.
pub(super) fn chat_provider_for_selected_model(
    host: &WidgetHostNative,
    usage: &Arc<UsageMeter>,
) -> Option<Box<dyn ChatProvider>> {
    provider_for_selected_model_impl(host, true, Some(usage))
}

/// [`provider_for_selected_model`] for a request that is part of an agent
/// CLI's chat turn (classifying it, modifying or drawing the design it asks
/// for): its tokens go into that turn's `usage`. API-key and ACP models
/// ignore `usage`; [`direct_modify_provider`] is their route.
pub(super) fn turn_provider_for_selected_model(
    host: &WidgetHostNative,
    usage: &Arc<UsageMeter>,
) -> Option<Box<dyn ChatProvider>> {
    provider_for_selected_model_impl(host, false, Some(usage))
}

/// Provider and usage meter of a direct modify turn, which only API-key and
/// ACP models take. An API-key model's requests are priced like its chat
/// turns ([`turn_usage_meter`]); an ACP agent reports nothing.
pub(super) fn direct_modify_provider(
    host: &WidgetHostNative,
) -> Option<(Box<dyn ChatProvider>, Arc<UsageMeter>)> {
    let state = host.editor_state();
    if let Some(entry) = state.chat.selected_model_entry() {
        if entry.builtin_provider_id.is_some() {
            let (provider, meter) = metered_builtin_provider(state, entry)?;
            return Some((Box::new(provider), meter));
        }
    }
    let provider = provider_for_selected_model(host)?;
    Some((provider, Arc::new(UsageMeter::new())))
}

fn provider_for_selected_model_impl(
    host: &WidgetHostNative,
    chat_session: bool,
    usage: Option<&Arc<UsageMeter>>,
) -> Option<Box<dyn ChatProvider>> {
    if let Some(entry) = host.editor_state().chat.selected_model_entry() {
        if entry.builtin_provider_id.is_some() {
            return provider_for_builtin(host.editor_state(), entry);
        }
        if let Some(id) = entry.acp_agent_id() {
            return provider_for_acp(host.editor_state(), id);
        }
    }
    provider_for_agent(
        host.editor_state().editor_ui.chat_selected_agent,
        chat_session,
        usage,
    )
}

/// A built-in provider wired for the tool-executing loop: the provider,
/// the UI tool channel it sends calls on, and the turn's usage meter.
pub(crate) type BuiltinToolTurn = (
    Box<dyn ChatProvider>,
    Receiver<ChatToolRequest>,
    Arc<de_ai::chat_usage::UsageMeter>,
);

/// A fresh usage meter for one built-in turn: priced when `entry`'s model
/// is served by Anthropic's own API (`de_ai::model_pricing`), tokens only
/// otherwise. Shared by the chat loop and the design-agent loop.
pub(crate) fn turn_usage_meter(
    entry: &ModelEntry,
    config: &BuiltinAgentConfig,
) -> Arc<de_ai::chat_usage::UsageMeter> {
    let price = entry
        .builtin_model_id()
        .and_then(|model| de_ai::model_pricing::first_party_price(&config.base_url, model));
    Arc::new(match price {
        Some(price) => de_ai::chat_usage::UsageMeter::with_price(price),
        None => de_ai::chat_usage::UsageMeter::new(),
    })
}

/// When the selected chat model is a ready builtin (API-key) entry,
/// build its provider with the canvas tool set + a fresh UI tool
/// channel — the GAP #32 tool-executing path. `None` falls through to
/// the plain provider routing.
///
/// The third value is the turn's usage meter (#398): every request of the
/// agent loop records its provider-reported tokens there, priced when the
/// model is served by Anthropic's own API (`de_ai::model_pricing`).
pub(crate) fn builtin_provider_with_tools(host: &WidgetHostNative) -> Option<BuiltinToolTurn> {
    let state = host.editor_state();
    let entry = state.chat.selected_model_entry()?;
    let (provider, meter) = metered_builtin_provider(state, entry)?;
    let (executor, tool_rx) = chat_tool_channel();
    // Issue #209: the full CRUD set is advertised regardless of the current
    // canvas selection. Gating write tools on a selected Frame made the
    // agent silently lose insert/update/move/delete whenever the user
    // chatted without a Frame selected (e.g. right after opening a file),
    // which read as "modification tools randomly drop". Mutation safety is
    // enforced at the execution sink (`execute_tool_requests`'s per-tool
    // validation), not by hiding definitions.
    // The user's own MCP servers that are ready join the turn (#402).
    let (defs, executor) =
        crate::mcp_runtime::agent_mcp_host::tools().extend(chat_tool_defs(), executor);
    let provider = provider.with_canvas_tools(defs, executor);
    Some((Box::new(provider), tool_rx, meter))
}

/// Model id to forward to the routed CLI transport, from the chat
/// panel's selected model entry (`chat.available_models[selected_model]`).
///
/// Only CLI-backed entries qualify:
/// - built-in entries (`builtin_provider_id`) carry their model in the
///   selected entry (`entry.value` is the composite
///   `builtin:<id>:<model>`, not a CLI wire id);
/// - ACP entries (`acp:<id>`) address an agent, not a model;
/// - an entry whose provider differs from the agent actually routed by
///   [`provider_for_agent`] must not leak its id to a different CLI
///   (selection sync normally keeps them aligned, but a stale index
///   after a rebuild could diverge).
///
/// Blank ids collapse to `None` so transports never emit an empty
/// model flag.
pub(crate) fn selected_cli_model_id(host: &WidgetHostNative) -> Option<String> {
    let state = host.editor_state();
    let entry = state.chat.selected_model_entry()?;
    if entry.builtin_provider_id.is_some() || entry.acp_agent_id().is_some() {
        return None;
    }
    let routed = de_editor_core::AgentProvider::ALL.get(state.editor_ui.chat_selected_agent)?;
    if *routed != entry.provider {
        return None;
    }
    let value = entry.value.trim();
    if value.is_empty() {
        return None;
    }
    Some(value.to_string())
}

pub(super) fn selected_builtin_agent_config(
    state: &EditorState,
    entry: &ModelEntry,
) -> Option<BuiltinAgentConfig> {
    let id = entry.builtin_provider_id.as_deref()?;
    let selected_model = entry.builtin_model_id()?;
    let mut config = state
        .editor_ui
        .agent_settings
        .builtin_agents
        .iter()
        .find(|agent| agent.id == id && agent.ready())?
        .clone();
    if !config.has_model(selected_model) {
        return None;
    }
    // Downstream provider construction remains single-model. Narrow the
    // cloned request config without mutating the persisted provider.
    config.models = vec![selected_model.to_string()];
    config.ready().then_some(config)
}

/// The ready API-key provider of `entry`, reporting into a fresh meter.
fn metered_builtin_provider(
    state: &EditorState,
    entry: &ModelEntry,
) -> Option<(ConfiguredBuiltinProvider, Arc<UsageMeter>)> {
    let config = selected_builtin_agent_config(state, entry)?;
    let meter = turn_usage_meter(entry, &config);
    let provider = ConfiguredBuiltinProvider::from_builtin_agent(&config)?
        .with_usage_meter(Arc::clone(&meter));
    Some((provider, meter))
}

fn provider_for_builtin(state: &EditorState, entry: &ModelEntry) -> Option<Box<dyn ChatProvider>> {
    let config = selected_builtin_agent_config(state, entry)?;
    let provider = ConfiguredBuiltinProvider::from_builtin_agent(&config)?;
    Some(Box::new(provider))
}

fn provider_for_acp(state: &EditorState, id: &str) -> Option<Box<dyn ChatProvider>> {
    let settings = &state.editor_ui.agent_settings;
    let config = settings.acp_agents.iter().find(|agent| {
        agent.id == id && agent.ready() && settings.acp_agent_verified_connected(&agent.id)
    })?;
    // Canvas tool surface for the agent (TS parity, agent.ts:503-521):
    // the live MCP server's HTTP endpoint when it is running. `None`
    // makes the provider refuse the turn with the TS error message.
    let mcp = state.editor_ui.agent_settings.mcp_server;
    let live_mcp_port = mcp.running.then_some(mcp.port);
    Some(Box::new(AcpProvider::new(
        acp_config_for_provider(config),
        live_mcp_port,
    )))
}

fn acp_config_for_provider(agent: &de_editor_core::AcpAgentConfig) -> de_acp::AcpAgentConfig {
    de_acp::AcpAgentConfig {
        id: agent.id.clone(),
        display_name: agent.display_name.clone(),
        connection_type: match agent.connection_type {
            de_editor_core::AcpConnectionType::Local => de_acp::ConnectionType::Local,
            de_editor_core::AcpConnectionType::Remote => de_acp::ConnectionType::Remote,
        },
        command: match agent.connection_type {
            de_editor_core::AcpConnectionType::Local => Some(agent.command.clone()),
            de_editor_core::AcpConnectionType::Remote => None,
        },
        args: agent.args.clone(),
        env: agent.env.clone(),
        url: agent.url.clone(),
        enabled: agent.enabled,
    }
}

pub(super) fn selected_provider_label(host: &WidgetHostNative) -> String {
    if let Some(entry) = host.editor_state().chat.selected_model_entry() {
        if let Some(id) = entry.builtin_provider_id.as_deref() {
            if let Some(agent) = host
                .editor_state()
                .editor_ui
                .agent_settings
                .builtin_agents
                .iter()
                .find(|agent| agent.id == id)
            {
                return agent.display_name.clone();
            }
        }
        if let Some(id) = entry.acp_agent_id() {
            if let Some(agent) = host
                .editor_state()
                .editor_ui
                .agent_settings
                .acp_agents
                .iter()
                .find(|agent| agent.id == id)
            {
                return agent.display_name.clone();
            }
        }
    }
    let agent_idx = host.editor_state().editor_ui.chat_selected_agent;
    de_editor_core::AgentProvider::ALL
        .get(agent_idx)
        .map(|a| a.name().to_string())
        .unwrap_or_else(|| "This agent".into())
}

#[cfg(test)]
mod routing_tests {
    use super::*;

    #[test]
    fn deepseek_harness_routes_to_the_dsh_subprocess_provider() {
        // ALL index 6 is the append-only DeepSeek Harness tail slot
        // (its persisted `connected` flag lives there too).
        assert_eq!(
            de_editor_core::AgentProvider::ALL[6],
            de_editor_core::AgentProvider::DeepSeekHarness
        );
        let design = provider_for_agent(6, false, None).expect("DSH routes to a provider");
        assert_eq!(design.provider_label(), "DeepSeek Harness");
        // The chat-session path routes the same CLI (single-shot
        // subprocess — there is no session-resume slot to join).
        let chat = provider_for_agent(6, true, None).expect("chat DSH routes too");
        assert_eq!(chat.provider_label(), "DeepSeek Harness");
        // Out-of-range agent indices stay unrouted (fail-closed).
        assert!(provider_for_agent(7, false, None).is_none());
    }

    #[test]
    fn every_all_index_has_a_provider_route() {
        // The ALL array is append-only, so routing must stay keyed to
        // it: a new tail entry with no route arm would silently fall
        // through to `None` and strand the user's agent picker.
        for index in 0..de_editor_core::AgentProvider::ALL.len() {
            let provider = provider_for_agent(index, false, None);
            assert!(
                provider.is_some(),
                "AgentProvider::ALL index {index} has no provider route"
            );
        }
    }
}
