use super::*;
use crate::EditorState;

const TWO: &str = r#"{"mcpServers": {
    "files": {"command": "npx", "args": ["-y", "server"], "env": {"TOKEN": "s3cret", "PORT": 8080}},
    "remote": {"url": "https://example.test/mcp", "headers": {"Authorization": "Bearer abc"}}
}}"#;

fn named<'a>(servers: &'a [AgentMcpServer], name: &str) -> &'a AgentMcpServer {
    servers.iter().find(|server| server.name == name).unwrap()
}

#[test]
fn a_new_server_starts_off_and_a_known_one_keeps_its_switch() {
    let mut servers = parse_servers(TWO, &[]).unwrap();
    assert_eq!(servers.len(), 2);
    assert!(servers.iter().all(|server| !server.enabled));
    servers[0].enabled = true;
    let on = servers[0].name.clone();
    let again = parse_servers(TWO, &servers).unwrap();
    for server in &again {
        assert_eq!(server.enabled, server.name == on);
    }
    assert_eq!(parse_servers("  ", &servers), Ok(Vec::new()));
}

#[test]
fn secrets_are_masked_in_the_editor_and_survive_an_untouched_apply() {
    let servers = parse_servers(TWO, &[]).unwrap();
    let shown = servers_json(&servers, true);
    for secret in ["s3cret", "8080", "Bearer abc"] {
        assert!(!shown.contains(secret), "{secret} is shown");
    }
    assert!(shown.contains(SECRET_MASK));
    assert_eq!(parse_servers(&shown, &servers).unwrap(), servers);

    let changed = shown.replacen(SECRET_MASK, "new", 1);
    let after = parse_servers(&changed, &servers).unwrap();
    assert_ne!(after, servers);

    // A mask under a new name has nothing behind it.
    let renamed = shown.replace("\"remote\"", "\"other\"");
    assert_eq!(
        parse_servers(&renamed, &servers),
        Err(AgentMcpConfigError::NoStoredValue {
            name: "other".into(),
            key: "Authorization".into()
        })
    );
}

#[test]
fn debug_output_never_carries_a_configured_value() {
    let mut servers = parse_servers(TWO, &[]).unwrap();
    servers.push(AgentMcpServer {
        name: "query".into(),
        enabled: true,
        transport: AgentMcpTransport::Http {
            url: "https://example.test/mcp?key=s3cret".into(),
            headers: BTreeMap::new(),
        },
    });
    let mut settings = crate::agent_settings::AgentSettings {
        agent_mcp_servers: servers,
        ..Default::default()
    };
    settings.scroll_y.offset = 1.0;
    let debug = format!("{settings:?}");
    for secret in ["s3cret", "8080", "Bearer abc"] {
        assert!(!debug.contains(secret), "{secret} is in {debug}");
    }
}

#[test]
fn a_bad_file_says_what_is_wrong() {
    let error = |text: &str| parse_servers(text, &[]).unwrap_err();
    assert_eq!(
        error("{\n  \"mcpServers\": }"),
        AgentMcpConfigError::Syntax {
            line: 2,
            column: 17
        }
    );
    assert_eq!(error("{}"), AgentMcpConfigError::NoServers);
    for entry in [
        r#"{}"#,
        r#"{"command": ""}"#,
        r#"{"command": "x", "args": [1]}"#,
        r#"{"command": "x", "env": {"A": []}}"#,
        r#"{"url": "file:///etc/passwd"}"#,
        r#"7"#,
    ] {
        let text = format!(r#"{{"mcpServers": {{"a": {entry}}}}}"#);
        assert_eq!(
            error(&text),
            AgentMcpConfigError::Entry { name: "a".into() },
            "{entry}"
        );
    }
    let many: Vec<String> = (0..=MAX_SERVERS)
        .map(|i| format!(r#""s{i}": {{"command": "x"}}"#))
        .collect();
    assert_eq!(
        error(&format!(r#"{{"mcpServers": {{{}}}}}"#, many.join(","))),
        AgentMcpConfigError::TooMany
    );
}

#[test]
fn a_preset_without_its_key_cannot_be_turned_on() {
    let mut state = EditorState::default();
    let settings = &mut state.editor_ui.agent_settings;
    for preset in AgentMcpPreset::ALL {
        assert!(settings.add_agent_mcp_preset(preset));
        assert!(!settings.add_agent_mcp_preset(preset), "once");
    }
    let at = |settings: &crate::agent_settings::AgentSettings, name: &str| {
        settings
            .agent_mcp_servers
            .iter()
            .position(|server| server.name == name)
            .unwrap()
    };
    let github = at(settings, "GitHub");
    assert!(settings.agent_mcp_servers[github].needs_setup());
    assert!(!settings.toggle_agent_mcp_server(github));
    let context7 = at(settings, "Context7");
    assert!(settings.toggle_agent_mcp_server(context7));
    assert!(settings.agent_mcp_servers[context7].enabled);
    assert!(settings.remove_agent_mcp_server(github));
    assert!(!settings.toggle_agent_mcp_server(99));
}

#[test]
fn a_rejected_json_leaves_the_list_alone() {
    let mut state = EditorState::default();
    state.editor_ui.agent_settings.agent_mcp_servers = parse_servers(TWO, &[]).unwrap();
    let before = state.editor_ui.agent_settings.agent_mcp_servers.clone();
    state.open_agent_mcp_json(false);
    assert!(crate::shader_source_editor::owns_keyboard(&state));
    crate::shader_source_editor::text(&mut state, '}', 0);
    assert!(!state.apply_shader_source_editor());
    let settings = &state.editor_ui.agent_settings;
    assert!(settings.agent_mcp_ui.json_error.is_some());
    assert_eq!(settings.agent_mcp_servers, before);
    crate::shader_source_editor::backspace(&mut state, 0);
    assert!(state.apply_shader_source_editor());
    let settings = &state.editor_ui.agent_settings;
    assert_eq!(settings.agent_mcp_ui.json_error, None);
    assert_eq!(
        named(&settings.agent_mcp_servers, "files").transport,
        named(&before, "files").transport
    );
}

/// What the user turned on was this program at this address. Anything else
/// needs their word again.
#[test]
fn a_server_that_would_run_something_else_starts_off() {
    let mut servers = parse_servers(TWO, &[]).unwrap();
    for server in &mut servers {
        server.enabled = true;
    }
    let shown = servers_json(&servers, false);
    let on = |text: &str, name: &str| named(&parse_servers(text, &servers).unwrap(), name).enabled;
    for (from, to, name) in [
        ("\"npx\"", "\"other\"", "files"),
        ("\"server\"", "\"another-package\"", "files"),
        ("example.test", "elsewhere.test", "remote"),
    ] {
        let edited = shown.replace(from, to);
        assert_ne!(edited, shown);
        assert!(!on(&edited, name), "{to}");
    }
    // Another key for the same server is not another server.
    assert!(on(&shown.replace("s3cret", "rotated"), "files"));
    assert!(on(&shown, "remote"));
}

#[test]
fn a_stored_secret_never_follows_to_another_target() {
    let servers = parse_servers(TWO, &[]).unwrap();
    let shown = servers_json(&servers, true);
    let refused = |text: &str, name: &str, key: &str| {
        assert_eq!(
            parse_servers(text, &servers),
            Err(AgentMcpConfigError::NoStoredValue {
                name: name.into(),
                key: key.into()
            }),
            "{text}"
        );
    };
    refused(
        &shown.replace("example.test", "elsewhere.test"),
        "remote",
        "Authorization",
    );
    refused(&shown.replace("\"npx\"", "\"other\""), "files", "PORT");
    let moved = format!(
        r#"{{"mcpServers": {{"files": {{"url": "https://e.test", "headers": {{"TOKEN": "{SECRET_MASK}"}}}}}}}}"#
    );
    refused(&moved, "files", "TOKEN");
}

#[test]
fn an_env_value_left_empty_on_purpose_is_no_missing_setup() {
    let text = r#"{"mcpServers": {"a": {"command": "x", "env": {"PROXY": ""}}}}"#;
    assert!(!parse_servers(text, &[]).unwrap()[0].needs_setup());
    assert!(AgentMcpPreset::GitHub.server().needs_setup());
}
