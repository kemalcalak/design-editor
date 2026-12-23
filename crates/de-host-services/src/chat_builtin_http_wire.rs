//! SSE transport + wire helpers for the built-in HTTP chat providers.
//!
//! The response pump, endpoint/base-URL normalization, and the
//! Anthropic / OpenAI SSE payload → `ChatDelta` parsers, carved off
//! `chat_builtin_http.rs` to keep both files under the 800-line cap.
//! `chat_builtin_http` re-exports this module's surface so existing
//! paths (`chat_builtin_http::map_openai_stop_reason`, …) are unchanged.
//!
//! The pure payload parsers (`parse_*_sse_data`, `map_*_stop_reason`,
//! `provider_endpoint`) moved to `de_ai::chat_sse`; this module re-exports them unchanged and keeps the
//! reqwest/tokio transport halves.

use std::time::Duration;

use de_ai::chat_provider::{ChatDelta, StopReason};
use de_ai::chat_usage::{TokenUsage, UsageMeter};
use futures::StreamExt;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::Instant;

pub use de_ai::chat_sse::{map_anthropic_stop_reason, map_openai_stop_reason};
pub(crate) use de_ai::chat_sse::{
    parse_anthropic_sse_data, parse_openai_sse_data, provider_endpoint,
};

use crate::chat_builtin_http::BuiltinHttpError;

// `apply_reasoning_wire_control` moved to `de_chat_agent::backoff` (pure
// code motion) so the shared agent loop and the daemon build request
// bodies through one entry point; re-exported unchanged.
pub use de_chat_agent::backoff::apply_reasoning_wire_control;

/// How long a finished OpenAI-compatible stream may still take to deliver
/// its trailing usage chunk before the turn completes without it.
const TRAILING_USAGE_GRACE: Duration = Duration::from_secs(2);

/// Where one wire reports token usage.
#[derive(Clone, Copy)]
pub(crate) struct UsageWire {
    /// Fold one event's usage into the request's counts; true if it had any.
    merge: fn(&mut TokenUsage, &Value) -> bool,
    /// The usage chunk may FOLLOW the event that finishes the reply.
    trails_finish: bool,
}

impl UsageWire {
    pub(crate) const OPENAI: Self = Self {
        merge: TokenUsage::merge_openai_event,
        trails_finish: true,
    };
    pub(crate) const ANTHROPIC: Self = Self {
        merge: TokenUsage::merge_anthropic_event,
        trails_finish: false,
    };
}

/// State of one response being read.
struct SseRead {
    parse: fn(&str) -> Option<ChatDelta>,
    wire: UsageWire,
    usage: TokenUsage,
    /// The `Done` or `Error` that ends the turn, held back until the usage
    /// is on the meter: the host reads the meter as soon as it sees `Done`.
    terminal: Option<ChatDelta>,
}

/// What to do after one SSE event.
enum Step {
    Continue,
    Stop,
    /// The receiver is gone.
    Closed,
}

impl SseRead {
    async fn event(&mut self, event_data: &mut String, tx: &mpsc::Sender<ChatDelta>) -> Step {
        let owned = std::mem::take(event_data);
        let data = owned.trim();
        if data.is_empty() {
            return Step::Continue;
        }
        let carried_usage = serde_json::from_str::<Value>(data)
            .is_ok_and(|value| (self.wire.merge)(&mut self.usage, &value));
        let end_marker = data == "[DONE]";
        if self.terminal.is_some() {
            // Past the finish only the usage is still wanted.
            return if carried_usage || end_marker {
                Step::Stop
            } else {
                Step::Continue
            };
        }
        match (self.parse)(data) {
            None => Step::Continue,
            Some(done @ ChatDelta::Done { .. }) => {
                self.terminal = Some(done);
                if self.wire.trails_finish && !carried_usage && !end_marker {
                    Step::Continue
                } else {
                    Step::Stop
                }
            }
            Some(error @ ChatDelta::Error(_)) => {
                self.terminal = Some(error);
                Step::Stop
            }
            Some(delta) => match tx.send(delta).await {
                Ok(()) => Step::Continue,
                Err(_) => Step::Closed,
            },
        }
    }

    /// Forward the reply's deltas and collect its usage. Returns true when
    /// the receiver is gone.
    async fn run(
        &mut self,
        resp: reqwest::Response,
        tx: &mpsc::Sender<ChatDelta>,
    ) -> Result<bool, BuiltinHttpError> {
        let mut stream = resp.bytes_stream();
        let mut buf = Vec::<u8>::new();
        let mut event_data = String::new();
        let mut deadline: Option<Instant> = None;

        loop {
            let next = match deadline {
                Some(at) => match tokio::time::timeout_at(at, stream.next()).await {
                    Ok(next) => next,
                    Err(_) => return Ok(false),
                },
                None => stream.next().await,
            };
            let Some(chunk) = next else {
                break;
            };
            if tx.is_closed() {
                return Ok(true);
            }
            let bytes = match chunk {
                Ok(bytes) => bytes,
                // The reply already finished; only its usage is lost.
                Err(_) if self.terminal.is_some() => return Ok(false),
                Err(e) => {
                    return Err(BuiltinHttpError::SseStream {
                        message: e.to_string(),
                    })
                }
            };
            buf.extend_from_slice(&bytes);
            while let Some(nl_pos) = buf.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = buf.drain(..=nl_pos).collect();
                let line = String::from_utf8_lossy(&line);
                let line = line.trim_end_matches('\n').trim_end_matches('\r');
                if line.is_empty() {
                    match self.event(&mut event_data, tx).await {
                        Step::Continue => continue,
                        Step::Stop => return Ok(false),
                        Step::Closed => return Ok(true),
                    }
                }
                push_data_line(&mut event_data, line);
            }
            if self.terminal.is_some() && deadline.is_none() {
                deadline = Some(Instant::now() + TRAILING_USAGE_GRACE);
            }
        }

        let line = String::from_utf8_lossy(&buf);
        push_data_line(
            &mut event_data,
            line.trim_end_matches('\n').trim_end_matches('\r'),
        );
        Ok(matches!(
            self.event(&mut event_data, tx).await,
            Step::Closed
        ))
    }
}

fn push_data_line(event_data: &mut String, line: &str) {
    if let Some(data) = line.strip_prefix("data:") {
        if !event_data.is_empty() {
            event_data.push('\n');
        }
        event_data.push_str(data.trim_start());
    }
}

/// Pump one streamed reply into `tx` and record the request on `meter`,
/// once, however the stream ends. Returns true when the turn's `Done` needs
/// no further sending.
pub(crate) async fn pump_sse_response(
    resp: reqwest::Response,
    tx: &mpsc::Sender<ChatDelta>,
    parse: fn(&str) -> Option<ChatDelta>,
    wire: UsageWire,
    meter: Option<&UsageMeter>,
) -> Result<bool, BuiltinHttpError> {
    let mut read = SseRead {
        parse,
        wire,
        usage: TokenUsage::default(),
        terminal: None,
    };
    let closed = read.run(resp, tx).await;
    if let Some(meter) = meter {
        meter.record(read.usage);
    }
    if closed? {
        return Ok(true);
    }
    let Some(terminal) = read.terminal else {
        return Ok(false);
    };
    let failed = matches!(terminal, ChatDelta::Error(_));
    if tx.send(terminal).await.is_ok() && failed {
        let _ = tx
            .send(ChatDelta::Done {
                stop_reason: StopReason::Aborted,
            })
            .await;
    }
    Ok(true)
}

pub(crate) fn normalize_provider_base_url(base_url: &str) -> Result<String, BuiltinHttpError> {
    let url =
        reqwest::Url::parse(base_url).map_err(|error| BuiltinHttpError::InvalidEndpointUrl {
            message: error.to_string(),
        })?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(BuiltinHttpError::EndpointUnsupportedScheme {
            scheme: url.scheme().to_string(),
        });
    }
    if url.host_str().is_none() {
        return Err(BuiltinHttpError::EndpointMissingHost);
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(BuiltinHttpError::EndpointHasQueryOrFragment);
    }
    Ok(url.as_str().trim_end_matches('/').to_string())
}
