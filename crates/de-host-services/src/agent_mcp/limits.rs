//! What a server may take: time, bytes and entries.

use std::time::Duration;

/// Start to tool list. The first `npx` run downloads the package.
pub(super) const CONNECT: Duration = Duration::from_secs(60);
/// One tool call.
pub(super) const CALL: Duration = Duration::from_secs(60);
/// Closing stdin to killing the process.
pub(super) const STOP_GRACE: Duration = Duration::from_millis(400);
/// Every server together, when the app quits.
pub(super) const SHUTDOWN: Duration = Duration::from_millis(1500);
/// One line or one HTTP answer.
pub(super) const MESSAGE_BYTES: usize = 8 * 1024 * 1024;
/// What of a tool's answer the model reads.
pub(super) const RESULT_CHARS: usize = 60_000;
pub(super) const DESCRIPTION_CHARS: usize = 1_500;
pub(super) const SCHEMA_BYTES: usize = 32 * 1024;
pub(super) const TOOL_PAGES: usize = 20;
pub(super) const TOOLS_PER_SERVER: usize = 128;
/// Tools one turn offers on top of the editor's own: providers refuse a
/// request with more than 128.
pub(super) const TOOLS_PER_TURN: usize = 90;
/// Calls waiting for one server.
pub(super) const QUEUE: usize = 8;
