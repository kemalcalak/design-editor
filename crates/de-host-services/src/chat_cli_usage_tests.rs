//! Lines in the documented shape of each CLI's output (sources in the
//! module docs), fed through the readers the transports use.

use super::*;

/// The lines of a short login (subscription) run of Claude Code 2.1.358,
/// reduced to the fields the reader uses, with neutral ids. The API-key and
/// multi-message cases below vary it along the documented shapes.
const INIT_LOGIN: &str =
    r#"{"type":"system","subtype":"init","session_id":"s1","apiKeySource":"none"}"#;
const INIT_KEY: &str =
    r#"{"type":"system","subtype":"init","session_id":"s1","apiKeySource":"ANTHROPIC_API_KEY"}"#;
const START_1: &str = r#"{"type":"stream_event","uuid":"u1","session_id":"s1","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"msg_1","usage":{"input_tokens":2,"cache_creation_input_tokens":12406,"cache_read_input_tokens":25301,"output_tokens":5}}}}"#;
const ASSISTANT_1: &str = r#"{"type":"assistant","session_id":"s1","parent_tool_use_id":null,"message":{"id":"msg_1","model":"claude-opus-5-5","role":"assistant","content":[{"type":"text","text":"hi"}],"usage":{"input_tokens":2,"cache_creation_input_tokens":12406,"cache_read_input_tokens":25301,"output_tokens":5}}}"#;
const DELTA_1: &str = r#"{"type":"stream_event","uuid":"u2","session_id":"s1","parent_tool_use_id":null,"event":{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"input_tokens":2,"cache_creation_input_tokens":12406,"cache_read_input_tokens":25301,"output_tokens":14}}}"#;
const RESULT: &str = r#"{"type":"result","subtype":"success","duration_ms":1,"duration_api_ms":1,"is_error":false,"num_turns":1,"session_id":"s1","result":"hi","total_cost_usd":0.00274141,"usage":{"input_tokens":2,"cache_creation_input_tokens":12406,"cache_read_input_tokens":25301,"output_tokens":14},"modelUsage":{"claude-opus-5-5":{"inputTokens":2,"outputTokens":14,"cacheReadInputTokens":25301,"cacheCreationInputTokens":12406,"webSearchRequests":0,"costUSD":0.00274141}}}"#;
const COST: f64 = 0.00274141;

/// A second model call that was stopped before it finished.
const START_2: &str = r#"{"type":"stream_event","uuid":"u3","session_id":"s1","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"msg_2","usage":{"input_tokens":5,"cache_creation_input_tokens":0,"cache_read_input_tokens":3300,"output_tokens":2}}}}"#;
/// A subagent on a second model spent 1,000 in / 50 out: `usage` leaves it
/// out, `modelUsage` includes it.
const RESULT_WITH_SUBAGENT: &str = r#"{"type":"result","subtype":"success","duration_ms":1,"duration_api_ms":1,"is_error":false,"num_turns":2,"session_id":"s1","result":"hi","total_cost_usd":0.0421,"usage":{"input_tokens":15,"cache_creation_input_tokens":200,"cache_read_input_tokens":6300,"output_tokens":120},"modelUsage":{"claude-opus-5-5":{"inputTokens":15,"outputTokens":120,"cacheReadInputTokens":6300,"cacheCreationInputTokens":200,"webSearchRequests":0,"costUSD":0.04},"claude-haiku-5-5":{"inputTokens":1000,"outputTokens":50,"cacheReadInputTokens":0,"cacheCreationInputTokens":0,"webSearchRequests":0,"costUSD":0.0021}}}"#;
const CRASHED: &str = r#"{"type":"result","subtype":"error_during_execution","duration_ms":1,"duration_api_ms":0,"is_error":true,"num_turns":0,"session_id":"s1","total_cost_usd":0,"usage":{"input_tokens":0,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":0},"modelUsage":{},"errors":["boom"]}"#;

/// Read `lines` as the SDK transport does (typed messages).
fn sdk(usage: &mut ClaudeRunUsage, lines: &[&str]) {
    for line in lines {
        let message: Message = serde_json::from_str(line).expect("an SDK message");
        usage.observe(&message);
    }
}

/// [`sdk`] on a fresh run against `base_url`.
fn sdk_run(base_url: Option<&str>, lines: &[&str]) -> Arc<UsageMeter> {
    let meter = Arc::new(UsageMeter::new());
    sdk(&mut ClaudeRunUsage::new(&meter, base_url), lines);
    meter
}

/// Read `lines` as the subprocess transport does (stdout).
fn stdout(cli: CliName, meter: &Arc<UsageMeter>, base_url: Option<&str>, lines: &[&str]) {
    let base_url = || base_url.map(str::to_string);
    let mut usage = SubprocessUsage::new(Some(cli), Some(meter), base_url);
    for line in lines {
        usage.observe(line);
    }
}

fn counts(meter: &UsageMeter) -> (Option<u64>, Option<u64>) {
    let total = meter.total();
    (total.input_tokens, total.output_tokens)
}

#[test]
fn a_claude_login_run_counts_once_and_shows_no_cost() {
    let run = [INIT_LOGIN, START_1, ASSISTANT_1, DELTA_1, RESULT];
    // The same numbers with and without the final line: the delta repeats
    // the input counts and replaces them.
    for lines in [&run[..], &run[..4]] {
        let meter = sdk_run(None, lines);
        assert_eq!(counts(&meter), (Some(37_709), Some(14)));
        assert_eq!(meter.total().cache_read_tokens, Some(25_301));
        assert_eq!(meter.total().cache_write_tokens, Some(12_406));
        assert_eq!(meter.total_cost_usd(), None);
    }
    let meter = Arc::new(UsageMeter::new());
    stdout(CliName::ClaudeCode, &meter, None, &run);
    assert_eq!(counts(&meter), (Some(37_709), Some(14)));
    assert_eq!(meter.total_cost_usd(), None);
    // A CLI too old to name its credential is not assumed to be metered.
    assert_eq!(sdk_run(None, &[RESULT]).total_cost_usd(), None);
}

#[test]
fn claude_shows_its_cost_only_for_a_key_on_anthropics_own_api() {
    let run = [INIT_KEY, START_1, ASSISTANT_1, DELTA_1, RESULT];
    for (base_url, cost) in [
        (None, Some(COST)),
        (Some("https://api.anthropic.com"), Some(COST)),
        (Some("https://gateway.example.test/anthropic"), None),
        (Some("http://localhost:4000"), None),
    ] {
        let typed = sdk_run(base_url, &run);
        let lines = Arc::new(UsageMeter::new());
        stdout(CliName::ClaudeCode, &lines, base_url, &run);
        for meter in [typed, lines] {
            assert_eq!(counts(&meter), (Some(37_709), Some(14)), "{base_url:?}");
            assert_eq!(meter.total_cost_usd(), cost, "{base_url:?}");
        }
    }
}

#[test]
fn a_claude_send_checks_the_base_url_it_forwards() {
    for (base_url, cost) in [
        ("https://api.anthropic.com", Some(COST)),
        ("https://gateway.example.test", None),
    ] {
        let meter = Arc::new(UsageMeter::new());
        let provider =
            crate::chat_claude::ClaudeCodeProvider::new().with_usage_meter(Arc::clone(&meter));
        let mut options = anthropic_agent_sdk::ClaudeAgentOptions::default();
        options
            .env
            .insert("ANTHROPIC_BASE_URL".into(), base_url.into());
        let mut usage = provider.run_usage(Some(&options)).expect("metered");
        sdk(&mut usage, &[INIT_KEY, RESULT]);
        assert_eq!(counts(&meter), (Some(37_709), Some(14)));
        assert_eq!(meter.total_cost_usd(), cost, "{base_url}");
    }
}

#[test]
fn claude_final_total_includes_its_subagents() {
    let meter = sdk_run(None, &[INIT_KEY, START_1, DELTA_1, RESULT_WITH_SUBAGENT]);
    // 15 + 200 + 6,300 on the main model, 1,000 on the subagent's.
    assert_eq!(counts(&meter), (Some(7_515), Some(170)));
    assert_eq!(meter.total_cost_usd(), Some(0.0421));
}

#[test]
fn a_stopped_claude_run_keeps_what_it_had_reported() {
    let meter = sdk_run(None, &[INIT_KEY, START_1, ASSISTANT_1, DELTA_1, START_2]);
    // Both prompts were sent; only the first reply was finished.
    assert_eq!(counts(&meter), (Some(37_709 + 3_305), Some(14)));
    assert_eq!(meter.total_cost_usd(), None, "no cost was reported yet");

    // A crash ends in a zeroed result, which erases nothing.
    let crashed = sdk_run(None, &[INIT_KEY, START_1, DELTA_1, CRASHED]);
    assert_eq!(counts(&crashed), (Some(37_709), Some(14)));
}

#[test]
fn claude_assistant_lines_count_a_message_once_and_no_placeholder_output() {
    let meter = Arc::new(UsageMeter::new());
    let lines = [INIT_KEY, ASSISTANT_1, ASSISTANT_1];
    stdout(CliName::ClaudeCode, &meter, None, &lines);
    assert_eq!(counts(&meter), (Some(37_709), None));
}

#[test]
fn absurd_counts_saturate() {
    let huge = RESULT.replace("25301", "18446744073709551615");
    let meter = sdk_run(None, &[INIT_LOGIN, &huge]);
    assert_eq!(counts(&meter), (Some(u64::MAX), Some(14)));
    let meter = Arc::new(UsageMeter::new());
    let mut usage = OpenCodeUsage::new(&meter);
    usage.observe(&opencode("m1", u64::MAX, u64::MAX, 0.0));
    usage.observe(&opencode("m2", 1, 1, 0.0));
    assert_eq!(counts(&meter), (Some(u64::MAX), Some(u64::MAX)));
}

#[test]
fn codex_reports_the_turn_when_it_completes() {
    let meter = Arc::new(UsageMeter::new());
    // The sample stream of the Codex docs.
    stdout(
        CliName::Codex,
        &meter,
        None,
        &[
            r#"{"type":"thread.started","thread_id":"0199a213-81c0-7800-8aa1-bbab2a035a53"}"#,
            r#"{"type":"turn.started"}"#,
            r#"{"type":"item.completed","item":{"id":"item_3","type":"agent_message","text":"Repo contains docs, sdk, and examples directories."}}"#,
        ],
    );
    assert_eq!(counts(&meter), (None, None), "nothing before the turn ends");
    stdout(
        CliName::Codex,
        &meter,
        None,
        &[
            r#"{"type":"turn.completed","usage":{"input_tokens":24763,"cached_input_tokens":24448,"output_tokens":122,"reasoning_output_tokens":0}}"#,
        ],
    );
    assert_eq!(counts(&meter), (Some(24_763), Some(122)));
    assert_eq!(meter.total().cache_read_tokens, Some(24_448));
    assert_eq!(meter.total_cost_usd(), None);
}

#[test]
fn text_that_only_mentions_usage_counts_nothing() {
    let meter = Arc::new(UsageMeter::new());
    stdout(
        CliName::Codex,
        &meter,
        None,
        &[
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"{\"type\":\"turn.completed\",\"usage\":{\"input_tokens\":9}}"}}"#,
            r#"{"type":"turn.completed","usage":{}}"#,
            r#"not json "turn.completed""#,
        ],
    );
    for cli in [CliName::GrokBuild, CliName::Antigravity, CliName::Dsh] {
        stdout(cli, &meter, None, &[RESULT]);
    }
    assert_eq!(meter.total(), TokenUsage::default());
}

fn opencode(id: &str, input: u64, output: u64, cost: f64) -> Value {
    serde_json::json!({
        "id": id, "role": "assistant", "cost": cost,
        "tokens": {
            "input": input, "output": output, "reasoning": 7,
            "cache": { "read": 1_000, "write": 20 }
        }
    })
}

#[test]
fn opencode_sums_its_disjoint_counts_once_per_message() {
    let meter = Arc::new(UsageMeter::new());
    let mut usage = OpenCodeUsage::new(&meter);
    usage.observe(&serde_json::json!({
        "id": "m1", "role": "assistant", "cost": 0,
        "tokens": { "input": 0, "output": 0, "reasoning": 0, "cache": { "read": 0, "write": 0 } }
    }));
    usage.observe(&serde_json::json!({ "id": "u1", "role": "user" }));
    assert_eq!(meter.total(), TokenUsage::default());
    usage.observe(&opencode("m1", 50, 30, 0.01));
    // The persisted message repeats the streamed one.
    usage.observe(&opencode("m1", 50, 30, 0.01));
    assert_eq!(counts(&meter), (Some(1_070), Some(37)));
    assert_eq!(meter.total_cost_usd(), Some(0.01));
    // One message without a price makes the turn's cost unknown.
    usage.observe(&opencode("m2", 1, 1, 0.0));
    assert_eq!(counts(&meter), (Some(2_091), Some(45)));
    assert_eq!(meter.total_cost_usd(), None);
}

#[test]
fn copilot_model_calls_add_up_without_a_cost() {
    let meter = UsageMeter::new();
    for _ in 0..2 {
        meter.record(copilot_usage(&serde_json::json!({
            "model": "gpt-5.5", "inputTokens": 400, "outputTokens": 20,
            "cacheReadTokens": 300, "cost": 1.0
        })));
    }
    assert_eq!(counts(&meter), (Some(800), Some(40)));
    assert_eq!(meter.total_cost_usd(), None);
}
