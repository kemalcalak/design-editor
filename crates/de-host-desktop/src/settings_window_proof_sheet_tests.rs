//! Proof sheets for the Settings window (#402): every page in both themes and
//! densities, a narrow and a short window, and one sheet per locale.
//! Ignored by default because they write files; run with
//!
//!   DE_PROOF_DIR=/tmp/proof cargo test -p de-host-desktop settings_window -- --ignored

use super::{host, painted, save, shoot_at, with_claude_connected, with_gateway, DPI, H, W};
use de_editor_core::agent_mcp_servers::{
    AgentMcpFailure, AgentMcpPreset, AgentMcpServer, AgentMcpStatus, AgentMcpTransport,
};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::editor_ui_state::ThemeMode;
use de_editor_core::AgentSettingsTab;
use de_host_native::WidgetHostNative;
use de_i18n::Locale;

const THEMES: [(ThemeMode, &str); 2] = [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")];

fn page(
    tab: AgentSettingsTab,
    theme: ThemeMode,
    density: ChromeDensity,
    locale: Locale,
) -> WidgetHostNative {
    let mut h = host(theme);
    with_claude_connected(&mut h);
    with_gateway(&mut h);
    let ui = &mut h.editor_state_mut().editor_ui;
    ui.locale = locale;
    ui.set_chrome_density(density);
    ui.agent_settings.tab = tab;
    ui.agent_settings.mcp_server.running = true;
    ui.agent_settings.mcp_cli_enabled[0] = true;
    ui.agent_settings.mcp_cli_enabled[1] = true;
    h
}

#[test]
#[ignore]
fn settings_window_sheets() {
    for density in ChromeDensity::ALL {
        for (theme, suffix) in THEMES {
            for tab in AgentSettingsTab::ALL {
                let name = |what: &str| {
                    format!("settings-{}{what}-{}-{suffix}", tab.label(), density.id())
                };
                let mut h = page(tab, theme, density, Locale::EnUs);
                shoot_at(&mut h, &name(""), W, H);
                shoot_at(&mut h, &name("-narrow"), 700.0, 620.0);
                shoot_at(&mut h, &name("-short"), W, 480.0);
            }
        }
    }
}

/// Scroll the open page to its end.
fn to_end(host: &mut WidgetHostNative) {
    host.editor_state_mut()
        .editor_ui
        .agent_settings
        .scroll_y
        .offset = 1.0e6;
}

/// A server of each state: ready, not set up, off, failed, connecting.
fn with_servers(host: &mut WidgetHostNative) {
    let settings = &mut host.editor_state_mut().editor_ui.agent_settings;
    for preset in AgentMcpPreset::ALL {
        settings.add_agent_mcp_preset(preset);
    }
    for (name, command) in [("Design tokens", "tokens-mcp"), ("Tickets", "tickets")] {
        settings.agent_mcp_servers.push(AgentMcpServer {
            name: name.into(),
            enabled: true,
            transport: AgentMcpTransport::Stdio {
                command: command.into(),
                args: Vec::new(),
                env: [("API_TOKEN".into(), "fixture-value".into())].into(),
            },
        });
    }
    for server in &mut settings.agent_mcp_servers {
        server.enabled |= server.name == "Context7";
    }
    let failure = AgentMcpFailure::Start {
        command: "tokens-mcp".into(),
    };
    settings.agent_mcp_ui.status = [
        (
            "Context7".into(),
            AgentMcpStatus::Ready {
                tools: 12,
                left_out: 0,
            },
        ),
        ("Design tokens".into(), AgentMcpStatus::Failed(failure)),
        ("Tickets".into(), AgentMcpStatus::Connecting),
    ]
    .into();
}

/// The ends of the long pages, and the menus and the JSON over them.
#[test]
#[ignore]
fn settings_window_states() {
    for density in ChromeDensity::ALL {
        for (theme, suffix) in THEMES {
            let open = |tab| page(tab, theme, density, Locale::EnUs);
            let shoot = |h: &mut WidgetHostNative, what: &str| {
                shoot_at(h, &format!("{what}-{}-{suffix}", density.id()), W, H);
            };
            let mut h = open(AgentSettingsTab::General);
            to_end(&mut h);
            shoot(&mut h, "general-end");
            let mut h = open(AgentSettingsTab::General);
            h.editor_state_mut()
                .editor_ui
                .agent_settings
                .language_menu
                .open = true;
            shoot(&mut h, "general-language");

            let mut h = open(AgentSettingsTab::Mcp);
            to_end(&mut h);
            shoot(&mut h, "mcp-servers-empty");
            let ui = &mut h.editor_state_mut().editor_ui;
            ui.agent_settings.agent_mcp_ui.add_menu_open = true;
            shoot(&mut h, "mcp-servers-menu");
            let ui = &mut h.editor_state_mut().editor_ui;
            ui.agent_settings.close_page_menus();
            with_servers(&mut h);
            shoot(&mut h, "mcp-servers-filled");
            h.editor_state_mut().open_agent_mcp_json(false);
            shoot(&mut h, "mcp-servers-json");
            de_editor_core::shader_source_editor::text(h.editor_state_mut(), '}', 0);
            h.editor_state_mut().apply_shader_source_editor();
            shoot(&mut h, "mcp-servers-json-error");
        }
    }
}

/// One sheet per locale and density: every page, stacked.
#[test]
#[ignore]
fn settings_window_locales() {
    for density in ChromeDensity::ALL {
        for locale in Locale::ALL {
            let (w, h) = (1000.0, 800.0);
            let (cw, ch) = ((w * DPI) as i32, (h * DPI) as i32);
            // Every page, then the ends of the two that scroll.
            let mut pages: Vec<_> = AgentSettingsTab::ALL
                .into_iter()
                .map(|tab| page(tab, ThemeMode::Dark, density, locale))
                .collect();
            for tab in [AgentSettingsTab::General, AgentSettingsTab::Mcp] {
                let mut end = page(tab, ThemeMode::Dark, density, locale);
                with_servers(&mut end);
                to_end(&mut end);
                pages.push(end);
            }
            let rows = pages.len().div_ceil(3) as i32;
            let mut sheet =
                skia_safe::surfaces::raster_n32_premul((cw * 3, ch * rows)).expect("sheet surface");
            for (at, mut page) in pages.into_iter().enumerate() {
                let shot = painted(&mut page, w, h).image_snapshot();
                let (x, y) = ((at as i32 % 3) * cw, (at as i32 / 3) * ch);
                sheet.canvas().draw_image(shot, (x, y), None);
            }
            save(&mut sheet, &format!("settings-{locale:?}-{}", density.id()));
        }
    }
}
