//! The MCP servers the built-in agent can use (#402): what the user wrote
//! down, and what became of each server in this run.
//!
//! A server is off until the user turns it on, and nothing is started or
//! contacted before that. The host reads the enabled entries, runs them and
//! publishes an [`AgentMcpStatus`] per name; the config never leaves the
//! app's own settings file. Env and header values are secrets: `Debug` leaves
//! them out, and the JSON the user edits shows [`SECRET_MASK`] in their place.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

/// Stands in the JSON for a stored env or header value. Left as it is, the
/// stored value stays.
pub const SECRET_MASK: &str = "••••••••";

/// Entries the list takes. Far above any real setup; it bounds what one
/// pasted file can start.
pub const MAX_SERVERS: usize = 32;

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum AgentMcpTransport {
    /// A program on this machine, spoken to over its standard streams.
    Stdio {
        command: String,
        args: Vec<String>,
        env: BTreeMap<String, String>,
    },
    /// A streamable-HTTP endpoint.
    Http {
        url: String,
        headers: BTreeMap<String, String>,
    },
}

impl AgentMcpTransport {
    /// The env variables or headers.
    pub fn secrets(&self) -> &BTreeMap<String, String> {
        match self {
            Self::Stdio { env, .. } => env,
            Self::Http { headers, .. } => headers,
        }
    }

    /// Whether both start the same program or contact the same address. The
    /// arguments count: to `npx`, `uvx` or `docker` they name the program.
    fn same_target(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Stdio { command, args, .. },
                Self::Stdio {
                    command: other_command,
                    args: other_args,
                    ..
                },
            ) => command == other_command && args == other_args,
            (Self::Http { url: a, .. }, Self::Http { url: b, .. }) => a == b,
            _ => false,
        }
    }

    /// Whether what the user agreed to run is unchanged. For a program that
    /// is its whole environment too: `NODE_OPTIONS`, `PATH` or a registry
    /// there decide what runs.
    fn same_run(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Stdio { .. }, Self::Stdio { .. }) => self == other,
            _ => self.same_target(other),
        }
    }
}

impl std::fmt::Debug for AgentMcpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&String> = self.secrets().keys().collect();
        match self {
            // Arguments and the URL can carry a token too.
            Self::Stdio { command, args, .. } => f
                .debug_struct("Stdio")
                .field("command", command)
                .field("args", &args.len())
                .field("env", &names)
                .finish(),
            Self::Http { .. } => f.debug_struct("Http").field("headers", &names).finish(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AgentMcpServer {
    /// Unique in the list; the agent sees it in the server's tool names.
    pub name: String,
    pub enabled: bool,
    pub transport: AgentMcpTransport,
}

impl AgentMcpServer {
    /// Whether a header the server needs was left empty, so contacting it
    /// would only fail. An empty env variable is a value like any other.
    pub fn needs_setup(&self) -> bool {
        match &self.transport {
            AgentMcpTransport::Stdio { .. } => false,
            AgentMcpTransport::Http { headers, .. } => headers.values().any(|v| is_blank(v)),
        }
    }
}

/// A value still to be filled in: empty, or a scheme without its token.
fn is_blank(value: &str) -> bool {
    matches!(value.trim(), "" | "Bearer")
}

/// What the host last saw of an enabled server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentMcpStatus {
    Connecting,
    Ready {
        /// What a turn offers.
        tools: usize,
        /// Listed by the server, but not offered.
        left_out: usize,
    },
    Failed(AgentMcpFailure),
}

/// Why a server is not running. Never carries an answer's text or a
/// configured value, which could hold a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentMcpFailure {
    Start { command: String },
    Stopped,
    Timeout,
    Unreachable,
    Refused { status: u16 },
    Protocol,
}

impl AgentMcpFailure {
    /// The i18n key of the message and what to put in it.
    pub fn message(&self) -> (&'static str, Vec<(&'static str, String)>) {
        match self {
            Self::Start { command } => (
                "settings.mcp.fail.start",
                vec![("command", command.clone())],
            ),
            Self::Stopped => ("settings.mcp.fail.stopped", Vec::new()),
            Self::Timeout => ("settings.mcp.fail.timeout", Vec::new()),
            Self::Unreachable => ("settings.mcp.fail.unreachable", Vec::new()),
            Self::Refused { status } => (
                "settings.mcp.fail.refused",
                vec![("status", status.to_string())],
            ),
            Self::Protocol => ("settings.mcp.fail.protocol", Vec::new()),
        }
    }
}

/// Why a servers JSON was not taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentMcpConfigError {
    /// Not JSON; the parser's 1-based position.
    Syntax {
        line: usize,
        column: usize,
    },
    /// No `mcpServers` object.
    NoServers,
    TooMany,
    /// An entry with neither `command` nor `url`, or a field of the wrong
    /// type.
    Entry {
        name: String,
    },
    /// The mask stands where nothing is stored.
    NoStoredValue {
        name: String,
        key: String,
    },
}

impl AgentMcpConfigError {
    /// The i18n key of the message and what to put in it.
    pub fn message(&self) -> (&'static str, Vec<(&'static str, String)>) {
        match self {
            Self::Syntax { line, column } => (
                "settings.mcp.json.syntax",
                vec![("line", line.to_string()), ("column", column.to_string())],
            ),
            Self::NoServers => ("settings.mcp.json.noServers", Vec::new()),
            Self::TooMany => (
                "settings.mcp.json.tooMany",
                vec![("count", MAX_SERVERS.to_string())],
            ),
            Self::Entry { name } => ("settings.mcp.json.entry", vec![("name", name.clone())]),
            Self::NoStoredValue { name, key } => (
                "settings.mcp.json.noStoredValue",
                vec![("name", name.clone()), ("key", key.clone())],
            ),
        }
    }
}

fn string_map(value: Option<&Value>) -> Option<BTreeMap<String, String>> {
    let Some(value) = value else {
        return Some(BTreeMap::new());
    };
    value
        .as_object()?
        .iter()
        .map(|(key, value)| {
            let text = match value {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                Value::Bool(on) => on.to_string(),
                _ => return None,
            };
            Some((key.clone(), text))
        })
        .collect()
}

fn transport(entry: &Map<String, Value>) -> Option<AgentMcpTransport> {
    let text = |key: &str| {
        let text = entry.get(key)?.as_str()?.trim();
        (!text.is_empty()).then(|| text.to_string())
    };
    if entry.contains_key("url") {
        let url = text("url").filter(|url| {
            let lower = url.to_ascii_lowercase();
            lower.starts_with("http://") || lower.starts_with("https://")
        })?;
        let headers = string_map(entry.get("headers"))?;
        return Some(AgentMcpTransport::Http { url, headers });
    }
    let command = text("command")?;
    let args = match entry.get("args") {
        None => Vec::new(),
        Some(args) => args
            .as_array()?
            .iter()
            .map(|arg| arg.as_str().map(str::to_string))
            .collect::<Option<_>>()?,
    };
    let env = string_map(entry.get("env"))?;
    Some(AgentMcpTransport::Stdio { command, args, env })
}

/// Put the stored values back where the mask still stands. A value goes only
/// to the program or address it was stored for.
fn unmask(
    name: &str,
    transport: &mut AgentMcpTransport,
    stored: Option<&AgentMcpServer>,
) -> Result<(), AgentMcpConfigError> {
    let stored = stored.filter(|server| server.transport.same_target(transport));
    let values = match transport {
        AgentMcpTransport::Stdio { env, .. } => env,
        AgentMcpTransport::Http { headers, .. } => headers,
    };
    for (key, value) in values.iter_mut().filter(|(_, value)| *value == SECRET_MASK) {
        *value = stored
            .and_then(|server| server.transport.secrets().get(key))
            .cloned()
            .ok_or_else(|| AgentMcpConfigError::NoStoredValue {
                name: name.to_string(),
                key: key.clone(),
            })?;
    }
    Ok(())
}

/// Read the `{"mcpServers": {...}}` JSON other MCP clients use. A server
/// already in `current` keeps its on / off; a new one, and one that would now
/// run something else, starts off.
pub fn parse_servers(
    text: &str,
    current: &[AgentMcpServer],
) -> Result<Vec<AgentMcpServer>, AgentMcpConfigError> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let root: Value = serde_json::from_str(text).map_err(|err| AgentMcpConfigError::Syntax {
        line: err.line(),
        column: err.column(),
    })?;
    let servers = root
        .get("mcpServers")
        .and_then(Value::as_object)
        .ok_or(AgentMcpConfigError::NoServers)?;
    if servers.len() > MAX_SERVERS {
        return Err(AgentMcpConfigError::TooMany);
    }
    servers
        .iter()
        .map(|(name, entry)| {
            let bad = || AgentMcpConfigError::Entry { name: name.clone() };
            if name.trim().is_empty() {
                return Err(bad());
            }
            let mut transport = entry.as_object().and_then(transport).ok_or_else(bad)?;
            let stored = current.iter().find(|server| server.name == *name);
            unmask(name, &mut transport, stored)?;
            Ok(AgentMcpServer {
                name: name.clone(),
                enabled: stored
                    .is_some_and(|server| server.enabled && server.transport.same_run(&transport)),
                transport,
            })
        })
        .collect()
}

/// `servers` as the JSON [`parse_servers`] reads. `mask` hides every stored
/// env and header value; one still to be filled in shows as it is.
pub fn servers_json(servers: &[AgentMcpServer], mask: bool) -> String {
    let values = |map: &BTreeMap<String, String>| {
        let shown = map.iter().map(|(key, value)| {
            let value = if mask && !is_blank(value) {
                SECRET_MASK
            } else {
                value
            };
            (key.clone(), Value::from(value))
        });
        Value::Object(shown.collect())
    };
    let mut entries = Map::new();
    for server in servers {
        let mut entry = Map::new();
        match &server.transport {
            AgentMcpTransport::Stdio { command, args, env } => {
                entry.insert("command".into(), command.as_str().into());
                entry.insert("args".into(), args.clone().into());
                if !env.is_empty() {
                    entry.insert("env".into(), values(env));
                }
            }
            AgentMcpTransport::Http { url, headers } => {
                entry.insert("url".into(), url.as_str().into());
                if !headers.is_empty() {
                    entry.insert("headers".into(), values(headers));
                }
            }
        }
        entries.insert(server.name.clone(), Value::Object(entry));
    }
    let root = serde_json::json!({ "mcpServers": entries });
    serde_json::to_string_pretty(&root).unwrap_or_default()
}

/// A server the "Add server" menu offers, ready but for its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentMcpPreset {
    Context7,
    Playwright,
    GitHub,
}

impl AgentMcpPreset {
    pub const ALL: [Self; 3] = [Self::Context7, Self::Playwright, Self::GitHub];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Context7 => "Context7",
            Self::Playwright => "Playwright",
            Self::GitHub => "GitHub",
        }
    }

    /// The entry the menu adds: off, like any new server.
    pub fn server(self) -> AgentMcpServer {
        let npx = |package: &str| AgentMcpTransport::Stdio {
            command: "npx".into(),
            args: vec!["-y".into(), package.into()],
            env: BTreeMap::new(),
        };
        let transport = match self {
            Self::Context7 => npx("@upstash/context7-mcp"),
            Self::Playwright => npx("@playwright/mcp@latest"),
            Self::GitHub => AgentMcpTransport::Http {
                url: "https://api.githubcopilot.com/mcp/".into(),
                headers: BTreeMap::from([("Authorization".to_string(), "Bearer ".to_string())]),
            },
        };
        AgentMcpServer {
            name: self.name().into(),
            enabled: false,
            transport,
        }
    }
}

/// What a press on the MCP page does to the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentMcpAction {
    /// Turn a server on or off; one that lacks a value opens the JSON.
    Toggle(usize),
    Remove(usize),
    EditJson,
    ToggleAddMenu,
    AddPreset(AgentMcpPreset),
    /// Any other server: the JSON with a sample entry to write over.
    AddCustom,
}

/// The page's own state around the list; never persisted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentMcpUi {
    pub status: BTreeMap<String, AgentMcpStatus>,
    pub add_menu_open: bool,
    /// Why Apply did not take the JSON; cleared by the next edit's Apply.
    pub json_error: Option<AgentMcpConfigError>,
}

impl crate::agent_settings::AgentSettings {
    /// Close the menus that stand over a page.
    pub fn close_page_menus(&mut self) {
        self.language_menu = Default::default();
        self.agent_mcp_ui.add_menu_open = false;
    }

    /// Turn server `index` on or off. One that still lacks a value cannot
    /// be turned on. Returns whether anything changed.
    pub fn toggle_agent_mcp_server(&mut self, index: usize) -> bool {
        let Some(server) = self.agent_mcp_servers.get_mut(index) else {
            return false;
        };
        if !server.enabled && server.needs_setup() {
            return false;
        }
        server.enabled = !server.enabled;
        self.agent_mcp_ui.status.remove(&server.name);
        true
    }

    pub fn remove_agent_mcp_server(&mut self, index: usize) -> bool {
        if index >= self.agent_mcp_servers.len() {
            return false;
        }
        let server = self.agent_mcp_servers.remove(index);
        self.agent_mcp_ui.status.remove(&server.name);
        true
    }

    /// Add `preset`, off. `false` when the list has it, or is full.
    pub fn add_agent_mcp_preset(&mut self, preset: AgentMcpPreset) -> bool {
        let taken = self
            .agent_mcp_servers
            .iter()
            .any(|server| server.name == preset.name());
        if taken || self.agent_mcp_servers.len() >= MAX_SERVERS {
            return false;
        }
        self.agent_mcp_servers.push(preset.server());
        true
    }
}

impl crate::EditorUiState {
    /// Whether the servers' JSON is open, over the Settings window.
    pub fn editing_mcp_servers(&self) -> bool {
        self.shader_editing.editor.as_ref().is_some_and(|editor| {
            editor.target == crate::shader_source_editor::SourceTarget::McpServers
        })
    }

    /// Close the servers' JSON, dropping an unapplied draft.
    pub fn close_mcp_servers_editor(&mut self) -> bool {
        let open = self.editing_mcp_servers();
        if open {
            self.shader_editing.editor = None;
            self.agent_settings.agent_mcp_ui.json_error = None;
        }
        open
    }
}

impl crate::EditorState {
    pub fn apply_agent_mcp_action(&mut self, action: AgentMcpAction) {
        let settings = &mut self.editor_ui.agent_settings;
        let menu_was_open = std::mem::take(&mut settings.agent_mcp_ui.add_menu_open);
        match action {
            AgentMcpAction::Toggle(index) => {
                let needs_setup = settings
                    .agent_mcp_servers
                    .get(index)
                    .is_some_and(|server| !server.enabled && server.needs_setup());
                if needs_setup {
                    self.open_agent_mcp_json(false);
                } else {
                    settings.toggle_agent_mcp_server(index);
                }
            }
            AgentMcpAction::Remove(index) => {
                settings.remove_agent_mcp_server(index);
            }
            AgentMcpAction::EditJson => self.open_agent_mcp_json(false),
            AgentMcpAction::ToggleAddMenu => settings.agent_mcp_ui.add_menu_open = !menu_was_open,
            AgentMcpAction::AddPreset(preset) => {
                if settings.add_agent_mcp_preset(preset) && preset.server().needs_setup() {
                    self.open_agent_mcp_json(false);
                }
            }
            AgentMcpAction::AddCustom => self.open_agent_mcp_json(true),
        }
    }

    /// Open the servers as JSON over the MCP page, secrets masked. `example`
    /// adds a sample entry to an empty list, to be written over.
    pub fn open_agent_mcp_json(&mut self, example: bool) {
        let settings = &mut self.editor_ui.agent_settings;
        settings.agent_mcp_ui.json_error = None;
        settings.agent_mcp_ui.add_menu_open = false;
        let mut servers = settings.agent_mcp_servers.clone();
        if example {
            servers.push(AgentMcpServer {
                name: "my-server".into(),
                enabled: false,
                transport: AgentMcpTransport::Stdio {
                    command: "npx".into(),
                    args: vec!["-y".into(), "package-name".into()],
                    env: BTreeMap::new(),
                },
            });
        }
        let text = servers_json(&servers, true);
        self.open_mcp_servers_editor(text);
    }

    /// Take the edited JSON. On an error the list stays and the page says
    /// what is wrong.
    pub(crate) fn apply_agent_mcp_json(&mut self, text: &str) -> bool {
        let settings = &mut self.editor_ui.agent_settings;
        match parse_servers(text, &settings.agent_mcp_servers) {
            Ok(servers) => {
                settings
                    .agent_mcp_ui
                    .status
                    .retain(|name, _| servers.iter().any(|server| server.name == *name));
                settings.agent_mcp_servers = servers;
                settings.agent_mcp_ui.json_error = None;
                true
            }
            Err(error) => {
                settings.agent_mcp_ui.json_error = Some(error);
                false
            }
        }
    }
}

#[cfg(test)]
#[path = "agent_mcp_servers_tests.rs"]
mod tests;
