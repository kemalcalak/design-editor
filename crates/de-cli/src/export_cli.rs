use std::path::Path;
use std::time::Duration;

use base64::Engine as _;
use serde_json::Value;

use crate::cli_error::CliError;
use crate::command_helpers::flag_value;
use crate::export_follow::{absolute, export_and_follow, export_status, Follow, Server};
use crate::mcp_http_cli::{post_within, tool_call_body, PostError};
use crate::{Command, Flags};

/// `de export` gets the file in the reply, so it has nothing to follow; it
/// waits this long for it.
const EXPORT_ITEM_TIMEOUT: Duration = Duration::from_secs(600);

/// How a job export (`export-frames`, `export-deck`) is waited for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct JobFlags {
    /// `--export-id`: join or finish that export instead of a new one.
    pub(crate) export_id: Option<String>,
    /// `--wait`: stop waiting after so many seconds.
    pub(crate) wait_secs: Option<u64>,
}

fn job_flags(flags: &Flags) -> Result<JobFlags, CliError> {
    let export_id = flag_value(flags, "export-id");
    if export_id.is_none() && flags.contains_key("export-id") {
        return Err(CliError::usage("--export-id needs an export's id"));
    }
    Ok(JobFlags {
        export_id,
        wait_secs: wait_flag(flags)?,
    })
}

/// `--wait N`: whole seconds, up to a day.
fn wait_flag(flags: &Flags) -> Result<Option<u64>, CliError> {
    let Some(raw) = flags.get("wait") else {
        return Ok(None);
    };
    raw.as_deref()
        .and_then(|raw| raw.parse::<u64>().ok())
        .filter(|secs| (1..=86_400).contains(secs))
        .map(Some)
        .ok_or_else(|| CliError::usage("--wait needs whole seconds from 1 to 86400"))
}

pub(crate) fn map_export_status(
    positionals: &[String],
    flags: &Flags,
) -> Result<Command, CliError> {
    let export_id = positionals
        .get(1)
        .cloned()
        .or_else(|| flag_value(flags, "export-id"));
    let output = flag_value(flags, "output").or_else(|| flag_value(flags, "output-dir"));
    if export_id.is_none() && output.is_none() {
        return Err(CliError::usage(
            "Usage: de export-status [<export-id>] [--output DIR|FILE] [--follow] [--wait SECONDS]",
        ));
    }
    let wait_secs = wait_flag(flags)?;
    Ok(Command::ExportStatus {
        export_id,
        output,
        follow: flags.contains_key("follow") || wait_secs.is_some(),
        wait_secs,
    })
}

pub(crate) fn run_export_status(
    server: Server,
    export_id: Option<String>,
    output: Option<&str>,
    follow: bool,
    wait_secs: Option<u64>,
) -> Result<String, CliError> {
    let location = output
        .map(|output| absolute(output, "--output"))
        .transpose()?;
    let target = Follow {
        server,
        export_id,
        location,
        limit: wait_secs.map(Duration::from_secs),
        patience: Default::default(),
    };
    export_status(target, follow)
}

pub(crate) fn map_export(flags: &Flags) -> Result<Command, CliError> {
    let item_id = flag_value(flags, "item");
    let selection = flags.contains_key("selection");
    if item_id.is_some() && selection {
        return Err(CliError::usage(
            "--item and --selection cannot be used together",
        ));
    }
    let format_flag = flag_value(flags, "format");
    let formats_flag = flag_value(flags, "formats");
    if let (Some(format), Some(formats)) = (&format_flag, &formats_flag) {
        if format != formats {
            return Err(CliError::usage(
                "--format and --formats cannot specify different values",
            ));
        }
    }
    let format = format_flag.or(formats_flag).unwrap_or_else(|| "png".into());
    if !matches!(
        format.as_str(),
        "png" | "jpeg" | "jpg" | "webp" | "svg" | "pdf"
    ) {
        return Err(CliError::Usage(format!(
            "unsupported export format {format:?}"
        )));
    }
    let output =
        flag_value(flags, "output").ok_or_else(|| CliError::usage("--output is required"))?;
    let scale = flag_value(flags, "scale");
    if let Some(value) = &scale {
        value
            .parse::<f32>()
            .map_err(|_| CliError::Usage(format!("--scale must be a number, got {value:?}")))?;
    }
    Ok(Command::Export {
        item_id,
        selection,
        output,
        format,
        scale,
        time_ms: time_ms_flag(flags)?,
    })
}

/// `--time-ms N`: the shader clock the daemon renders this export at (#8).
/// Only "is it a number" is checked here; the daemon owns the range check
/// (`timeMs`, 0..=3600000) so the CLI and MCP callers hear the same error.
fn time_ms_flag(flags: &Flags) -> Result<Option<String>, CliError> {
    let time_ms = flag_value(flags, "time-ms");
    match &time_ms {
        Some(value) => {
            parse_time_ms(value)?;
        }
        // A bare `--time-ms` must not silently export at time 0.
        None if flags.contains_key("time-ms") => {
            return Err(CliError::usage("--time-ms needs a value in milliseconds"));
        }
        None => {}
    }
    Ok(time_ms)
}

fn parse_time_ms(value: &str) -> Result<f64, CliError> {
    value
        .parse::<f64>()
        .ok()
        .filter(|ms| ms.is_finite())
        .ok_or_else(|| CliError::Usage(format!("--time-ms must be a number, got {value:?}")))
}

/// Add `timeMs` to a tool call's arguments when `--time-ms` was given.
pub(crate) fn insert_time_ms(
    arguments: &mut serde_json::Map<String, Value>,
    time_ms: Option<&str>,
) -> Result<(), CliError> {
    if let Some(time_ms) = time_ms {
        arguments.insert("timeMs".into(), Value::from(parse_time_ms(time_ms)?));
    }
    Ok(())
}

pub(crate) fn run_export(
    port: u16,
    token: &str,
    item_id: Option<&str>,
    output: &str,
    format: &str,
    scale: Option<&str>,
    time_ms: Option<&str>,
) -> Result<String, CliError> {
    let mut arguments = serde_json::Map::new();
    if let Some(item_id) = item_id {
        arguments.insert("itemId".into(), Value::String(item_id.into()));
    }
    arguments.insert("format".into(), Value::String(format.into()));
    if let Some(scale) = scale {
        let scale = scale
            .parse::<f64>()
            .map_err(|_| CliError::Usage(format!("--scale must be a number, got {scale:?}")))?;
        arguments.insert("scale".into(), Value::from(scale));
    }
    insert_time_ms(&mut arguments, time_ms)?;
    let response = post_within(
        port,
        token,
        &tool_call_body("export_item", &Value::Object(arguments).to_string()),
        EXPORT_ITEM_TIMEOUT,
    )
    .map_err(|error| match error {
        PostError::NoReply(error) => CliError::Transport(format!(
            "client stopped waiting for the export ({error}); nothing was written to {output}, \
             so it is safe to run it again"
        )),
        other => other.into(),
    })?;
    write_export_response(&response, Path::new(output))
}

pub(crate) fn map_export_deck(flags: &Flags) -> Result<Command, CliError> {
    let format = flag_value(flags, "format").unwrap_or_else(|| "pptx".into());
    if !matches!(format.as_str(), "pptx" | "html" | "pdf" | "hyperframes") {
        return Err(CliError::Usage(format!(
            "unsupported deck format {format:?}: must be one of pptx, html, pdf, hyperframes"
        )));
    }
    let output =
        flag_value(flags, "output").ok_or_else(|| CliError::usage("--output is required"))?;
    Ok(Command::ExportDeck {
        output,
        format,
        job: job_flags(flags)?,
    })
}

/// Export the active page's boards as a deck.
///
/// Unlike `run_export`, the bytes never travel: the daemon writes the deck
/// itself. That makes the path the daemon's to resolve, and its working
/// directory is not the caller's — so a relative `--output` is made absolute
/// here, against the shell the user actually typed in.
pub(crate) fn run_export_deck(
    server: Server,
    output: &str,
    format: &str,
    job: &JobFlags,
) -> Result<String, CliError> {
    let output = absolute(output, "--output")?;
    let mut arguments = serde_json::Map::new();
    arguments.insert("format".into(), format.into());
    arguments.insert("outputPath".into(), output.as_str().into());
    export_and_follow(follow(server, output, job), "export_deck", arguments)
}

fn follow<'a>(server: Server<'a>, location: String, job: &JobFlags) -> Follow<'a> {
    Follow {
        server,
        export_id: job.export_id.clone(),
        location: Some(location),
        limit: job.wait_secs.map(Duration::from_secs),
        patience: Default::default(),
    }
}

pub(crate) fn write_export_response(response: &str, output: &Path) -> Result<String, CliError> {
    let value: Value = serde_json::from_str(response).map_err(|error| {
        CliError::Payload(format!("export_item returned invalid JSON: {error}"))
    })?;
    let encoded = value
        .get("bytes_base64")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::Payload("export_item response is missing bytes_base64".into()))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| {
            CliError::Payload(format!("export_item returned invalid Base64: {error}"))
        })?;
    std::fs::write(output, bytes).map_err(|error| {
        CliError::Io(format!(
            "cannot write export to {}: {error}",
            output.display()
        ))
    })?;

    let mut summary = serde_json::json!({
        "output": output.to_string_lossy(),
        "itemId": value.get("itemId").and_then(Value::as_str).unwrap_or(""),
        "itemType": value.get("itemType").and_then(Value::as_str).unwrap_or(""),
        "format": value.get("format").and_then(Value::as_str).unwrap_or(""),
    });
    // An SVG export lists what the file leaves out; pass it on.
    if let Some(warnings) = value.get("warnings") {
        summary["warnings"] = warnings.clone();
    }
    Ok(summary.to_string())
}

pub(crate) fn map_export_frames(flags: &Flags) -> Result<Command, CliError> {
    let format = flag_value(flags, "format").unwrap_or_else(|| "png".into());
    if !matches!(format.as_str(), "png" | "jpeg" | "jpg" | "webp" | "svg") {
        return Err(CliError::Usage(format!(
            "unsupported frame format {format:?}: must be one of png, jpeg, webp, svg"
        )));
    }
    let output_dir = flag_value(flags, "output-dir")
        .or_else(|| flag_value(flags, "output"))
        .ok_or_else(|| CliError::usage("--output-dir is required"))?;
    Ok(Command::ExportFrames {
        output_dir,
        format,
        time_ms: time_ms_flag(flags)?,
        job: job_flags(flags)?,
    })
}

/// Batch-export every top-level frame. Like `run_export_deck`, the daemon
/// does the writing, so a relative directory is resolved against the caller's
/// shell rather than the daemon's working directory.
pub(crate) fn run_export_frames(
    server: Server,
    output_dir: &str,
    format: &str,
    time_ms: Option<&str>,
    job: &JobFlags,
) -> Result<String, CliError> {
    let directory = absolute(output_dir, "--output-dir")?;
    let mut arguments = serde_json::Map::new();
    arguments.insert("format".into(), format.into());
    arguments.insert("outputDir".into(), directory.as_str().into());
    insert_time_ms(&mut arguments, time_ms)?;
    export_and_follow(follow(server, directory, job), "export_frames", arguments)
}
