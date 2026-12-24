//! Following a server-side export (#280).
//!
//! `de export-frames` and `de export-deck` start a job under an id made here
//! and then ask for its status until it ends, so no single read has to
//! outlast the export and a lost reply loses nothing: the id is known before
//! the first byte is sent. `de export-status` looks at one from outside.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use crate::cli_error::CliError;
use crate::mcp_http_cli::{post_within, tool_call_body, PostError};
use de_rpc_transport::POST_TIMEOUT;

/// Polling starts here and backs off to [`POLL_MAX`]: a short export should
/// not wait for a long one's interval.
const POLL_MIN: Duration = Duration::from_millis(50);
const POLL_MAX: Duration = Duration::from_secs(1);
/// One status read: the answer comes from a small file.
const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
/// How long nothing may listen on the port before the client stops waiting.
/// Covers a restart on the same port.
const SERVER_GONE: Duration = Duration::from_secs(15);
/// How long a listening server may stay silent: a headless one answers
/// nothing else while it works on another client's call.
const SERVER_SILENCE: Duration = Duration::from_secs(60);
/// An export that ends sooner stays silent on stderr.
const QUIET: Duration = Duration::from_secs(2);

/// The server a command talks to.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Server<'a> {
    pub(crate) port: u16,
    pub(crate) token: &'a str,
    /// `--port` was given, so a printed command has to repeat it.
    pub(crate) port_explicit: bool,
}

/// What to follow and how to name it to the user.
#[derive(Debug, Clone)]
pub(crate) struct Follow<'a> {
    pub(crate) server: Server<'a>,
    /// The export's id; `None` asks for the latest one at `location`.
    pub(crate) export_id: Option<String>,
    /// The absolute `outputDir` / `outputPath`.
    pub(crate) location: Option<String>,
    /// Stop waiting after this long (`--wait`).
    pub(crate) limit: Option<Duration>,
    pub(crate) patience: Patience,
}

/// How long the client keeps trying; tests shorten it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Patience {
    pub(crate) gone: Duration,
    pub(crate) silence: Duration,
    pub(crate) quiet: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            gone: SERVER_GONE,
            silence: SERVER_SILENCE,
            quiet: QUIET,
        }
    }
}

/// An id no other export has: the time, this process, and the output.
pub(crate) fn new_export_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("exp-{nanos:x}-{:x}", std::process::id())
}

/// Start `tool` with `arguments` as a job and wait for it. Returns the
/// tool's own reply plus the job's `exportId`, `state` and `manifest`.
pub(crate) fn export_and_follow(
    follow: Follow,
    tool: &str,
    mut arguments: Map<String, Value>,
) -> Result<String, CliError> {
    let id = follow.export_id.clone().unwrap_or_else(new_export_id);
    let follow = Follow {
        export_id: Some(id.clone()),
        ..follow
    };
    arguments.insert("exportId".into(), id.into());
    arguments.insert("wait".into(), false.into());
    let started = Instant::now();
    let body = tool_call_body(tool, &Value::Object(arguments).to_string());
    let status = match post_within(follow.server.port, follow.server.token, &body, POST_TIMEOUT) {
        Ok(reply) => {
            let status = parse(&reply)?;
            if status.get("exportId").is_none() {
                // A server from before export jobs: it waited and answered
                // itself.
                return Ok(reply);
            }
            Some(status)
        }
        // Sent, but no answer: the export may well be running, and its id
        // finds out.
        Err(PostError::NoReply(_)) => None,
        Err(error) => return Err(error.into()),
    };
    follow.wait(status, started, true)
}

/// `de export-status`: one report, or with `wait` the end of the export.
pub(crate) fn export_status(follow: Follow, wait: bool) -> Result<String, CliError> {
    if wait {
        return follow.wait(None, Instant::now(), false);
    }
    Ok(parse(&follow.ask()?)?.to_string())
}

fn parse(reply: &str) -> Result<Value, CliError> {
    serde_json::from_str(reply)
        .map_err(|error| CliError::Payload(format!("the server returned invalid JSON: {error}")))
}

impl Follow<'_> {
    /// Ask for the export's status once.
    fn ask(&self) -> Result<String, PostError> {
        let mut arguments = Map::new();
        if let Some(id) = &self.export_id {
            arguments.insert("exportId".into(), id.as_str().into());
        }
        if let Some(location) = &self.location {
            arguments.insert("location".into(), location.as_str().into());
        }
        post_within(
            self.server.port,
            self.server.token,
            &tool_call_body("get_export_status", &Value::Object(arguments).to_string()),
            STATUS_TIMEOUT,
        )
    }

    /// Poll until the export is no longer running, and answer for it.
    /// `status` is its last report, `None` before the first. `just_sent`: a
    /// server that does not know the export yet may still be starting it.
    pub(crate) fn wait(
        mut self,
        mut status: Option<Value>,
        started: Instant,
        just_sent: bool,
    ) -> Result<String, CliError> {
        let mut interval = POLL_MIN;
        let mut silent_since: Option<Instant> = None;
        let mut reported = None;
        loop {
            if let Some(status) = &status {
                // The id pins the export: a later one to the same place is
                // another.
                if self.export_id.is_none() {
                    self.export_id = status["exportId"].as_str().map(str::to_string);
                }
                if status["state"] != "running" {
                    return self.finished(status);
                }
                if started.elapsed() >= self.patience.quiet {
                    self.report(status, &mut reported);
                }
            }
            if self.limit.is_some_and(|limit| started.elapsed() >= limit) {
                return Err(self.stopped_waiting("--wait is over", status.as_ref()));
            }
            // The first question of all needs no pause.
            if status.is_some() || silent_since.is_some() {
                std::thread::sleep(interval);
                interval = (interval * 2).min(POLL_MAX);
            }
            let (error, allowed) = match self.ask() {
                Ok(reply) => {
                    status = Some(parse(&reply)?);
                    silent_since = None;
                    continue;
                }
                Err(PostError::Unreachable(error)) => (error.to_string(), self.patience.gone),
                Err(PostError::NoReply(error)) => (error, self.patience.silence),
                // An HTTP status such as 503 comes from an overloaded server.
                Err(PostError::Failed(CliError::Transport(error))) => {
                    (error, self.patience.silence)
                }
                Err(PostError::Failed(CliError::Tool(error))) if just_sent && status.is_none() => {
                    (error, self.patience.silence)
                }
                Err(PostError::Failed(error)) => return Err(error),
            };
            if silent_since.get_or_insert_with(Instant::now).elapsed() >= allowed {
                let first = error.lines().next().unwrap_or_default();
                let why = format!("no answer ({first})");
                return Err(self.stopped_waiting(&why, status.as_ref()));
            }
        }
    }

    /// Progress on stderr, a line per change.
    fn report(&self, status: &Value, reported: &mut Option<u64>) {
        let done = settled(status);
        if reported.is_none() {
            eprintln!(
                "export {} is running on the server; if this command is cut short, run: {}",
                self.export_id.as_deref().unwrap_or_default(),
                self.reattach()
            );
        }
        if *reported != Some(done) {
            eprintln!("exported {}", progress(status));
            *reported = Some(done);
        }
    }

    /// The reply for an export that is no longer running.
    fn finished(&self, status: &Value) -> Result<String, CliError> {
        let id = status["exportId"].as_str().unwrap_or_default();
        match status["state"].as_str() {
            Some("interrupted") => Err(CliError::Tool(format!(
                "export {id} was interrupted ({} done): {}. Finish the rest with: {}",
                progress(status),
                status["error"]
                    .as_str()
                    .unwrap_or("the server stopped before it ended"),
                self.resume(status)
            ))),
            Some("stale") => Err(CliError::Tool(format!(
                "export {id} finished, but its files in {} were replaced or removed since",
                status["output"].as_str().unwrap_or_default()
            ))),
            _ => {
                let landed = format!(
                    "{} of {} files landed",
                    status["counts"]["completed"], status["counts"]["expected"]
                );
                if let Some(error) = status["error"].as_str() {
                    return Err(CliError::Tool(format!(
                        "export {id} failed ({landed}): {error}"
                    )));
                }
                let mut result = status["result"].clone();
                for key in ["exportId", "state", "manifest"] {
                    if let Some(value) = status.get(key) {
                        result[key] = value.clone();
                    }
                }
                if status["state"] == "complete" {
                    return Ok(result.to_string());
                }
                Err(CliError::Incomplete {
                    report: result.to_string(),
                    message: format!("export {id} is not complete: {landed}"),
                })
            }
        }
    }

    fn stopped_waiting(&self, why: &str, last: Option<&Value>) -> CliError {
        let last = last.map_or_else(String::new, |status| {
            format!(" ({} at its last answer)", progress(status))
        });
        CliError::StillRunning(format!(
            "client stopped waiting: {why}; server state unknown\n\
             export {} may still be running on the server{last}\n\
             its files land in {}\n\
             check on it, without starting it again: {}",
            self.export_id.as_deref().unwrap_or_default(),
            self.location.as_deref().unwrap_or("its output folder"),
            self.reattach()
        ))
    }

    /// The command that reattaches to this export.
    fn reattach(&self) -> String {
        let mut command = "de export-status".to_string();
        if let Some(id) = &self.export_id {
            command.push_str(&format!(" {id}"));
        }
        if let Some(location) = &self.location {
            command.push_str(&format!(" --output {}", quoted(location)));
        }
        command.push_str(" --follow");
        self.with_port(command)
    }

    /// The command that finishes an interrupted export.
    fn resume(&self, status: &Value) -> String {
        let (command, flag) = match status["kind"].as_str() {
            Some("deck") => ("export-deck", "--output"),
            _ => ("export-frames", "--output-dir"),
        };
        let text = |key: &str| status[key].as_str().unwrap_or_default().to_string();
        let time = match status["timeMs"].as_f64() {
            Some(time) if time != 0.0 => format!(" --time-ms {time}"),
            _ => String::new(),
        };
        self.with_port(format!(
            "de {command} {flag} {} --format {}{time} --export-id {}",
            quoted(&text("output")),
            text("format"),
            text("exportId")
        ))
    }

    fn with_port(&self, command: String) -> String {
        if self.server.port_explicit {
            format!("{command} --port {}", self.server.port)
        } else {
            command
        }
    }
}

/// Outputs that landed or failed.
fn settled(status: &Value) -> u64 {
    let count = |key: &str| status["counts"][key].as_u64().unwrap_or(0);
    count("completed") + count("failed")
}

fn progress(status: &Value) -> String {
    format!("{} of {}", settled(status), status["counts"]["expected"])
}

/// A path as one shell word.
fn quoted(path: &str) -> String {
    // A backslash is an ordinary character only in a Windows path.
    let plain =
        |c: char| c.is_alphanumeric() || "/._-:~".contains(c) || (cfg!(windows) && c == '\\');
    if !path.is_empty() && path.chars().all(plain) {
        path.to_string()
    } else if cfg!(windows) {
        format!("\"{path}\"")
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

/// `path` against the caller's working directory, not the server's.
pub(crate) fn absolute(path: &str, flag: &str) -> Result<String, CliError> {
    std::path::absolute(Path::new(path))
        .map(|path| path.display().to_string())
        .map_err(|error| CliError::Usage(format!("cannot resolve {flag}: {error}")))
}

#[cfg(test)]
#[path = "export_follow_tests.rs"]
mod tests;
