//! A server behind a streamable-HTTP endpoint: one POST per message,
//! answered with JSON or an event stream.

use std::collections::BTreeMap;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, CONTENT_TYPE};
use serde_json::Value;

use super::error::McpClientError;
use super::limits;
use super::protocol::{
    answer_to, cancelled_params, notification_message, request_message, Transport, CANCELLED,
};
use super::sse::SseEvents;

const SESSION: &str = "mcp-session-id";
const VERSION: &str = "mcp-protocol-version";

pub(super) struct HttpTransport {
    client: reqwest::Client,
    url: String,
    session: Option<HeaderValue>,
    /// What the server agreed to; none before that.
    version: Option<HeaderValue>,
    next_id: u64,
}

impl HttpTransport {
    pub(super) fn new(
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<Self, McpClientError> {
        let mut own = HeaderMap::new();
        for (name, value) in headers {
            let name = HeaderName::try_from(name.as_str()).map_err(|_| McpClientError::Protocol)?;
            let mut value =
                HeaderValue::try_from(value.trim()).map_err(|_| McpClientError::Protocol)?;
            value.set_sensitive(true);
            own.insert(name, value);
        }
        let client = reqwest::Client::builder()
            .use_rustls_tls()
            .default_headers(own)
            .connect_timeout(Duration::from_secs(10))
            // A redirect would carry the user's headers to another address.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| McpClientError::Unreachable)?;
        Ok(Self {
            client,
            url: url.to_string(),
            session: None,
            version: None,
            next_id: 1,
        })
    }

    async fn post(&mut self, message: &Value) -> Result<reqwest::Response, McpClientError> {
        let mut request = self
            .client
            .post(&self.url)
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json, text/event-stream")
            .body(message.to_string());
        if let Some(session) = &self.session {
            request = request.header(SESSION, session.clone());
        }
        if let Some(version) = &self.version {
            request = request.header(VERSION, version.clone());
        }
        let response = request.send().await.map_err(|error| {
            if error.is_timeout() {
                McpClientError::Timeout
            } else {
                McpClientError::Unreachable
            }
        })?;
        let status = response.status();
        if status.as_u16() == 404 && self.session.is_some() {
            return Err(McpClientError::SessionLost);
        }
        if !status.is_success() {
            return Err(McpClientError::Status(status.as_u16()));
        }
        if let Some(session) = response.headers().get(SESSION) {
            self.session = Some(session.clone());
        }
        Ok(response)
    }
}

/// The answer to `id` in a JSON or event-stream body.
async fn read_answer(id: u64, mut response: reqwest::Response) -> Result<Value, McpClientError> {
    let streamed = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|kind| kind.to_str().ok())
        .is_some_and(|kind| kind.starts_with("text/event-stream"));
    let mut body = Vec::new();
    let mut events = SseEvents::default();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| McpClientError::Unreachable)?
    {
        if !streamed {
            body.extend_from_slice(&chunk);
        } else {
            for event in events.push(&chunk) {
                let answer = serde_json::from_str::<Value>(&event)
                    .ok()
                    .and_then(|message| answer_to(id, &message));
                if let Some(answer) = answer {
                    return answer;
                }
            }
        }
        if body.len().max(events.held()) > limits::MESSAGE_BYTES {
            return Err(McpClientError::Protocol);
        }
    }
    let message: Value = serde_json::from_slice(&body).map_err(|_| McpClientError::Protocol)?;
    answer_to(id, &message).unwrap_or(Err(McpClientError::Protocol))
}

#[async_trait::async_trait]
impl Transport for HttpTransport {
    async fn request(&mut self, method: &str, params: Value) -> Result<Value, McpClientError> {
        let id = self.next_id;
        self.next_id += 1;
        let response = self.post(&request_message(id, method, params)).await?;
        read_answer(id, response).await
    }

    async fn notify(&mut self, method: &str, params: Option<Value>) -> Result<(), McpClientError> {
        self.post(&notification_message(method, params))
            .await
            .map(drop)
    }

    async fn give_up(&mut self) -> Result<(), McpClientError> {
        // Every message has a connection of its own: whatever comes of this
        // one, the next can go out.
        let _ = self
            .notify(CANCELLED, cancelled_params(self.next_id - 1))
            .await;
        Ok(())
    }

    fn negotiated(&mut self, version: &str) {
        self.version = HeaderValue::try_from(version).ok();
    }

    fn answers_apart(&self) -> bool {
        true
    }

    async fn closed(&mut self) {
        std::future::pending().await
    }

    async fn close(&mut self) {
        // Let the endpoint forget the session; it is not worth a wait.
        if let Some(session) = self.session.take() {
            let goodbye = self.client.delete(&self.url).header(SESSION, session);
            let _ = tokio::time::timeout(limits::STOP_GRACE, goodbye.send()).await;
        }
    }
}
