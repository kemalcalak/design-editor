//! A server that is a program on this machine: one JSON message per line on
//! its standard streams. The process gets a group of its own and goes with
//! its connection, children included.

use std::collections::BTreeMap;

use de_process_io::LineStreamChild;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::ChildStdout;

use super::error::McpClientError;
use super::limits;
use super::protocol::{
    answer_to, cancelled_params, notification_message, reply_to, request_message, Transport,
    CANCELLED,
};

pub(super) struct StdioTransport {
    child: LineStreamChild,
    stdout: BufReader<ChildStdout>,
    /// The line read so far; kept here so a wait that is given up loses
    /// nothing.
    line: Vec<u8>,
    /// A line is on its way out. Still set after a wait that was given up,
    /// half of it may be in the pipe.
    sending: bool,
    next_id: u64,
}

impl StdioTransport {
    pub(super) fn start(
        command: &str,
        args: &[String],
        env: &BTreeMap<String, String>,
    ) -> Result<Self, McpClientError> {
        let failed = || McpClientError::Start {
            command: command.to_string(),
        };
        let found = crate::chat_spawn::resolve_binary(command);
        // Windows hands an unknown name to `cmd /c`, which starts and then
        // exits: that would read as a server that stopped. A PATH of the
        // server's own may still know the name.
        let own_path = env.keys().any(|key| key.eq_ignore_ascii_case("PATH"));
        if cfg!(windows) && found.is_none() && !own_path && !command.contains(['/', '\\']) {
            return Err(failed());
        }
        let binary = found.map_or_else(
            || command.to_string(),
            |path| path.to_string_lossy().into_owned(),
        );
        let mut process = crate::chat_spawn::build_command(&binary, args);
        process.envs(env);
        let mut child = LineStreamChild::spawn_command(process).map_err(|_| failed())?;
        let stdout = child.take_lines().ok_or_else(failed)?.into_inner();
        // Servers log there. Read it so the pipe never fills, keep nothing:
        // a log line can repeat a key.
        if let Some(mut stderr) = child.take_stderr() {
            tokio::spawn(async move {
                let mut sink = [0_u8; 4096];
                while matches!(stderr.read(&mut sink).await, Ok(n) if n > 0) {}
            });
        }
        Ok(Self {
            child,
            stdout,
            line: Vec::new(),
            sending: false,
            next_id: 1,
        })
    }

    async fn send(&mut self, message: &Value) -> Result<(), McpClientError> {
        let mut line = message.to_string();
        line.push('\n');
        if self.sending {
            return Err(McpClientError::Stopped);
        }
        self.sending = true;
        let sent = self.child.feed(line).await;
        self.sending = false;
        sent.map_err(|_| McpClientError::Stopped)
    }

    /// The next line that is a JSON object. Anything else a program prints
    /// is passed over.
    async fn receive(&mut self) -> Result<Value, McpClientError> {
        loop {
            let chunk = self
                .stdout
                .fill_buf()
                .await
                .map_err(|_| McpClientError::Stopped)?;
            if chunk.is_empty() {
                return Err(McpClientError::Stopped);
            }
            let end = chunk.iter().position(|byte| *byte == b'\n');
            let taken = end.map_or(chunk.len(), |at| at + 1);
            self.line.extend_from_slice(&chunk[..taken]);
            self.stdout.consume(taken);
            if self.line.len() > limits::MESSAGE_BYTES {
                return Err(McpClientError::Protocol);
            }
            if end.is_none() {
                continue;
            }
            let line = std::mem::take(&mut self.line);
            if let Ok(message @ Value::Object(_)) = serde_json::from_slice(&line) {
                return Ok(message);
            }
        }
    }
}

#[async_trait::async_trait]
impl Transport for StdioTransport {
    async fn request(&mut self, method: &str, params: Value) -> Result<Value, McpClientError> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&request_message(id, method, params)).await?;
        loop {
            let message = self.receive().await?;
            if let Some(answer) = answer_to(id, &message) {
                return answer;
            }
            if let Some(reply) = reply_to(&message) {
                self.send(&reply).await?;
            }
        }
    }

    async fn notify(&mut self, method: &str, params: Option<Value>) -> Result<(), McpClientError> {
        self.send(&notification_message(method, params)).await
    }

    async fn give_up(&mut self) -> Result<(), McpClientError> {
        self.notify(CANCELLED, cancelled_params(self.next_id - 1))
            .await
    }

    async fn closed(&mut self) {
        while let Ok(message) = self.receive().await {
            if let Some(reply) = reply_to(&message) {
                if self.send(&reply).await.is_err() {
                    return;
                }
            }
        }
    }

    async fn close(&mut self) {
        // Dropping the child kills whatever this leaves.
        let _ = self.child.kill_graceful(limits::STOP_GRACE).await;
    }
}
