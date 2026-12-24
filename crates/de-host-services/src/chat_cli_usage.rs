//! Token usage and cost as the agent CLIs report them (#463).
//!
//! Every reader here fills one [`RunUsage`]: the running total of one CLI
//! run, replaced whenever the CLI reports a newer one. A CLI that reports
//! both step counts and a final total is therefore never counted twice, and
//! a run cut short keeps what it had reported by then.
//!
//! Where each format comes from:
//!
//! - **Claude Code** (`stream-json`): the Agent SDK's cost tracking guide,
//!   <https://code.claude.com/docs/en/agent-sdk/cost-tracking>, and the
//!   vendored SDK's `Message` types. The final `result` carries `usage` (the
//!   main loop only), `modelUsage` (subagents included) and
//!   `total_cost_usd`. Until then `stream_event` lines carry the API's own
//!   `message_start` / `message_delta` usage. An `assistant` line repeats
//!   its message's usage once per content block under one `message.id`, and
//!   its `output_tokens` is a placeholder.
//! - **Codex** (`codex exec --json`): `turn.completed` carries `usage`
//!   (`codex-rs/exec/src/exec_events.rs`; sample line in
//!   <https://learn.chatgpt.com/docs/non-interactive-mode>). The cached and
//!   cache-write counts are parts of `input_tokens`. It reports nothing
//!   before the turn completes, and never a cost.
//! - **OpenCode** (HTTP server): an assistant message's `tokens` and `cost`
//!   (`packages/sdk/js/src/gen/types.gen.ts` of v1.15.0, the version the
//!   transport was verified against). The five token counts are disjoint.
//! - **GitHub Copilot** (SDK): the `assistant.usage` event, one per model
//!   call (`AssistantUsageData` in `github-copilot-sdk`). Its `cost` is a
//!   billing multiplier, not money, so only tokens are kept.
//!
//! Grok Build, Antigravity and DeepSeek Harness document no usage in the
//! output formats the transports read, so they record nothing.

use std::sync::Arc;

use anthropic_agent_sdk::types::Message;
use de_ai::chat_provider::CliName;
use de_ai::chat_usage::{RunUsage, TokenUsage, UsageMeter};
use de_ai::model_pricing::is_first_party_url;
use serde_json::Value;

use crate::chat_subprocess::SubprocessProvider;

/// `apiKeySource` of a Claude Code run that uses no API key: a claude.ai
/// login or a bearer token.
const NO_API_KEY: &str = "none";
/// The value the SDK documents for the same login.
const OAUTH: &str = "oauth";

/// The `ANTHROPIC_BASE_URL` a Claude Code child runs with: this process's or
/// the login shell's environment, then the user's Claude settings files.
pub(crate) fn claude_base_url() -> Option<String> {
    crate::provider_probe::claude_env_var("ANTHROPIC_BASE_URL")
}

/// Usage of one Claude Code run.
pub(crate) struct ClaudeRunUsage {
    run: RunUsage,
    /// Usage per API message, in arrival order; repeats of an id are one
    /// message.
    messages: Vec<(String, TokenUsage)>,
    /// Whether the run is billed by API key, so its cost figure is money
    /// spent. With a subscription the CLI still prints a list-price
    /// estimate, which is not what the user pays.
    billed_by_key: bool,
    /// Whether the run talks to Anthropic's own API. The CLI prices every
    /// run at Anthropic's list price, which a proxy or gateway does not
    /// charge.
    first_party: bool,
}

impl ClaudeRunUsage {
    /// `base_url` is the run's `ANTHROPIC_BASE_URL`, `None` when unset.
    pub(crate) fn new(meter: &Arc<UsageMeter>, base_url: Option<&str>) -> Self {
        Self {
            run: meter.begin_run(),
            messages: Vec::new(),
            billed_by_key: false,
            first_party: is_first_party_url(base_url.unwrap_or_default()),
        }
    }

    /// Read one SDK message.
    pub(crate) fn observe(&mut self, message: &Message) {
        match message {
            Message::System { subtype, data } if subtype == "init" => self.init(data),
            Message::StreamEvent { event, .. } => self.stream_event(event),
            Message::Result {
                usage,
                total_cost_usd,
                model_usage,
                ..
            } => {
                let mut total = TokenUsage::default();
                for model in model_usage.values() {
                    total.add(claude_model_usage(
                        model.input_tokens,
                        model.output_tokens,
                        model.cache_read_input_tokens,
                        model.cache_creation_input_tokens,
                    ));
                }
                self.finish(total, usage.as_ref(), *total_cost_usd);
            }
            _ => {}
        }
    }

    /// Read one parsed `stream-json` line.
    fn observe_line(&mut self, line: &Value) {
        match line.get("type").and_then(Value::as_str) {
            Some("system") if line.get("subtype").and_then(Value::as_str) == Some("init") => {
                self.init(line);
            }
            Some("stream_event") => {
                if let Some(event) = line.get("event") {
                    self.stream_event(event);
                }
            }
            Some("assistant") => self.assistant(line),
            Some("result") => {
                let mut total = TokenUsage::default();
                let models = line.get("modelUsage").and_then(Value::as_object);
                for model in models.into_iter().flat_map(|models| models.values()) {
                    let count = |name| model.get(name).and_then(Value::as_u64).unwrap_or(0);
                    total.add(claude_model_usage(
                        count("inputTokens"),
                        count("outputTokens"),
                        count("cacheReadInputTokens"),
                        count("cacheCreationInputTokens"),
                    ));
                }
                let cost = line.get("total_cost_usd").and_then(Value::as_f64);
                self.finish(total, line.get("usage"), cost);
            }
            _ => {}
        }
    }

    fn init(&mut self, data: &Value) {
        self.billed_by_key = data
            .get("apiKeySource")
            .and_then(Value::as_str)
            .is_some_and(|source| source != NO_API_KEY && source != OAUTH);
    }

    fn stream_event(&mut self, event: &Value) {
        if event.get("type").and_then(Value::as_str) == Some("message_start") {
            let id = event
                .pointer("/message/id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut usage = TokenUsage::default();
            usage.merge_anthropic_event(event);
            self.started(id, usage);
        } else if let Some((_, usage)) = self.messages.last_mut() {
            if usage.merge_anthropic_event(event) {
                self.publish();
            }
        }
    }

    fn assistant(&mut self, line: &Value) {
        let (Some(id), Some(usage)) = (
            line.pointer("/message/id").and_then(Value::as_str),
            line.pointer("/message/usage"),
        ) else {
            return;
        };
        self.started(id, TokenUsage::from_anthropic(usage));
    }

    /// Count a message the first time its id is seen. The output count a
    /// message starts with is a placeholder, so it is left unknown.
    fn started(&mut self, id: &str, usage: TokenUsage) {
        if !id.is_empty() && self.messages.iter().any(|(seen, _)| seen == id) {
            return;
        }
        let usage = TokenUsage {
            output_tokens: None,
            ..usage
        };
        self.messages.push((id.to_string(), usage));
        self.publish();
    }

    fn publish(&self) {
        let mut total = TokenUsage::default();
        for (_, usage) in &self.messages {
            total.add(*usage);
        }
        self.run.set(total, None);
    }

    /// The run's own total replaces the message counts, unless it is
    /// zeroed, which is how a crashed run ends.
    fn finish(&mut self, by_model: TokenUsage, main_loop: Option<&Value>, cost: Option<f64>) {
        let total = if spent_nothing(&by_model) {
            main_loop
                .map(TokenUsage::from_anthropic)
                .unwrap_or_default()
        } else {
            by_model
        };
        if spent_nothing(&total) {
            return;
        }
        let cost = cost.filter(|cost| self.billed_by_key && self.first_party && *cost > 0.0);
        self.run.set(total, cost);
    }
}

fn claude_model_usage(input: u64, output: u64, cache_read: u64, cache_write: u64) -> TokenUsage {
    TokenUsage {
        input_tokens: Some(input.saturating_add(cache_read).saturating_add(cache_write)),
        output_tokens: Some(output),
        cache_read_tokens: Some(cache_read),
        cache_write_tokens: Some(cache_write),
        cache_write_1h_tokens: None,
    }
}

fn spent_nothing(usage: &TokenUsage) -> bool {
    usage.input_tokens.unwrap_or(0) == 0 && usage.output_tokens.unwrap_or(0) == 0
}

impl SubprocessProvider {
    /// Report each send's tokens into `meter`, when the CLI prints them.
    pub fn with_usage_meter(mut self, meter: Arc<UsageMeter>) -> Self {
        self.usage = Some(meter);
        self
    }
}

/// Usage of one subprocess run, read off its stdout lines.
pub(crate) enum SubprocessUsage {
    Claude(ClaudeRunUsage),
    Codex(RunUsage),
    /// The CLI reports nothing, or nobody asked.
    Silent,
}

impl SubprocessUsage {
    /// `base_url` resolves `ANTHROPIC_BASE_URL`, asked only for a metered
    /// Claude Code run.
    pub(crate) fn new(
        cli: Option<CliName>,
        meter: Option<&Arc<UsageMeter>>,
        base_url: impl FnOnce() -> Option<String>,
    ) -> Self {
        match (cli, meter) {
            (Some(CliName::ClaudeCode), Some(meter)) => {
                Self::Claude(ClaudeRunUsage::new(meter, base_url().as_deref()))
            }
            (Some(CliName::Codex), Some(meter)) => Self::Codex(meter.begin_run()),
            _ => Self::Silent,
        }
    }

    pub(crate) fn observe(&mut self, line: &str) {
        // The marker keeps long text lines from being parsed a second time.
        let parse = |markers: &[&str]| {
            markers
                .iter()
                .any(|marker| line.contains(marker))
                .then(|| serde_json::from_str::<Value>(line.trim()).ok())
                .flatten()
        };
        match self {
            Self::Claude(usage) => {
                if let Some(line) = parse(&["\"usage\"", "\"apiKeySource\""]) {
                    usage.observe_line(&line);
                }
            }
            Self::Codex(run) => {
                let Some(line) = parse(&["\"turn.completed\""]) else {
                    return;
                };
                if line.get("type").and_then(Value::as_str) == Some("turn.completed") {
                    let usage = codex_usage(line.get("usage"));
                    if usage.reported() {
                        run.set(usage, None);
                    }
                }
            }
            Self::Silent => {}
        }
    }
}

fn codex_usage(usage: Option<&Value>) -> TokenUsage {
    let count = |name| usage.and_then(|u| u.get(name)).and_then(Value::as_u64);
    TokenUsage {
        input_tokens: count("input_tokens"),
        output_tokens: count("output_tokens"),
        cache_read_tokens: count("cached_input_tokens"),
        cache_write_tokens: count("cache_write_input_tokens"),
        cache_write_1h_tokens: None,
    }
}

/// Usage of one OpenCode turn: the assistant messages of its own session.
pub(crate) struct OpenCodeUsage {
    run: RunUsage,
    messages: Vec<(String, TokenUsage, Option<f64>)>,
}

impl OpenCodeUsage {
    pub(crate) fn new(meter: &Arc<UsageMeter>) -> Self {
        Self {
            run: meter.begin_run(),
            messages: Vec::new(),
        }
    }

    /// Read one message's `info`: a later report of the same message
    /// replaces the earlier one.
    pub(crate) fn observe(&mut self, info: &Value) {
        if info.get("role").and_then(Value::as_str) != Some("assistant") {
            return;
        }
        let (Some(id), Some(tokens)) = (
            info.get("id").and_then(Value::as_str),
            info.get("tokens").filter(|tokens| tokens.is_object()),
        ) else {
            return;
        };
        let count = |path| tokens.pointer(path).and_then(Value::as_u64).unwrap_or(0);
        let (read, write) = (count("/cache/read"), count("/cache/write"));
        let usage = TokenUsage {
            input_tokens: Some(count("/input").saturating_add(read).saturating_add(write)),
            output_tokens: Some(count("/output").saturating_add(count("/reasoning"))),
            cache_read_tokens: Some(read),
            cache_write_tokens: Some(write),
            cache_write_1h_tokens: None,
        };
        // A message carries zeros until its first step ends.
        if spent_nothing(&usage) {
            return;
        }
        // Zero is what OpenCode reports for a model it has no price for and
        // for a subscription.
        let cost = info
            .get("cost")
            .and_then(Value::as_f64)
            .filter(|cost| *cost > 0.0);
        match self.messages.iter_mut().find(|(seen, ..)| seen == id) {
            Some(message) => (message.1, message.2) = (usage, cost),
            None => self.messages.push((id.to_string(), usage, cost)),
        }
        let mut total = TokenUsage::default();
        let mut total_cost = Some(0.0);
        for (_, usage, cost) in &self.messages {
            total.add(*usage);
            total_cost = total_cost.zip(*cost).map(|(sum, cost)| sum + cost);
        }
        self.run.set(total, total_cost);
    }
}

/// Read the data of a Copilot `assistant.usage` event: one model call.
pub(crate) fn copilot_usage(data: &Value) -> TokenUsage {
    let count = |name| data.get(name).and_then(Value::as_u64);
    TokenUsage {
        input_tokens: count("inputTokens"),
        output_tokens: count("outputTokens"),
        cache_read_tokens: count("cacheReadTokens"),
        cache_write_tokens: count("cacheWriteTokens"),
        cache_write_1h_tokens: None,
    }
}

#[cfg(test)]
#[path = "chat_cli_usage_tests.rs"]
mod tests;
