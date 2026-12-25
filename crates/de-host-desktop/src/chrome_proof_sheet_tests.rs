//! Proof sheets for the floating chrome (#402): the file pill, the action
//! pill and the tool rail, Home, the command palette, the property panel at
//! its content height, narrow windows and one sheet per locale.
//! Ignored by default because they write files; run with
//!
//!   DE_PROOF_DIR=/tmp/proof cargo test -p de-host-desktop chrome_proof -- --ignored

use super::{host, painted, save, shoot_at, with_claude_connected, DPI, H, W};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::command_palette::PaletteMode;
use de_editor_core::editor_ui_state::{RecentFile, ThemeMode};
use de_editor_core::{NodeId, RecentView, Tool};
use de_host_native::WidgetHostNative;
use de_i18n::Locale;

const BOARD: &str = r##"{"version":"1.0.0",
 "variables":{"ink":{"type":"color","value":"#17181c"}},
 "pages":[{"id":"p1","name":"Home","children":[
  {"type":"frame","id":"landing","name":"Landing / Home","x":0,"y":0,"width":600,"height":440,
   "fill":[{"type":"solid","color":"#f6f6f4"}],"children":[
    {"type":"text","id":"title","name":"Headline","x":48,"y":44,"content":"Plan your week in one view","fontSize":30,"fontWeight":800,
     "fill":[{"type":"solid","color":"$ink"}]},
    {"type":"frame","id":"start","name":"Start button","x":48,"y":122,"width":"fit_content","height":"fit_content",
     "layout":"horizontal","gap":8,"padding":[10,16],"cornerRadius":8,"alignItems":"center","justifyContent":"center",
     "fill":[{"type":"solid","color":"$ink"}],"children":[
      {"type":"text","id":"label","name":"Label","content":"Start free","fontSize":13,
       "fill":[{"type":"solid","color":"#ffffff"}]}]},
    {"type":"rectangle","id":"shape","name":"Event","x":48,"y":190,"width":160,"height":90,"cornerRadius":[12,12,4,4],
     "rotation":4,"opacity":0.8,"blendMode":"multiply",
     "fill":[{"type":"solid","color":"#cfe0ff"},{"type":"linear_gradient","angle":90,
      "stops":[{"offset":0,"color":"#3355ff"},{"offset":1,"color":"#ffffff"}]}],
     "stroke":{"thickness":2,"align":"inside","fill":[{"type":"solid","color":"#3355ff"}]},
     "effects":[{"type":"shadow","offsetX":0,"offsetY":4,"blur":12,"spread":0,"color":"#00000040"}]}]}]},
  {"id":"p2","name":"Pricing","children":[
   {"type":"frame","id":"button","name":"Comparison table","reusable":true,"x":0,"y":0,"width":104,"height":36,"children":[]}]}]
}"##;

fn editor(theme: ThemeMode, density: ChromeDensity, locale: Locale) -> WidgetHostNative {
    let mut h = host(theme);
    let document = jian_ops_schema::load_str(BOARD)
        .expect("proof fixture parses")
        .value;
    h.install_imported_state(de_editor_core::EditorState::from_document(document));
    with_claude_connected(&mut h);
    let state = h.editor_state_mut();
    state.viewport.pan_x = 420.0;
    state.viewport.pan_y = 150.0;
    let ui = &mut state.editor_ui;
    ui.home.hide();
    ui.agent_settings_open = false;
    ui.theme_mode = theme;
    ui.locale = locale;
    ui.set_chrome_density(density);
    ui.sidebar_open = false;
    ui.file_name_display = Some("Weekly planner".into());
    ui.document_dirty = false;
    h
}

fn select(h: &mut WidgetHostNative, id: &str) {
    h.editor_state_mut().set_single_selection(NodeId::new(id));
}

fn home(
    theme: ThemeMode,
    density: ChromeDensity,
    locale: Locale,
    files: usize,
) -> WidgetHostNative {
    let mut h = editor(theme, density, locale);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let ui = &mut h.editor_state_mut().editor_ui;
    ui.home.show(false);
    ui.home.mcp_client = Some("Claude Code".into());
    ui.agent_settings.mcp_server.running = true;
    ui.recent_files = [
        ("Weekly planner", 240),
        ("Delivery app", 90_000),
        ("Ops dashboard", 260_000),
        ("Roadmap deck", 700_000),
        (
            "Onboarding flow for the new mobile app, second draft",
            900_000,
        ),
    ]
    .iter()
    .take(files)
    .map(|(name, age)| RecentFile {
        path: format!("/Users/me/designs/{name}.de"),
        modified_at: now.saturating_sub(*age),
    })
    .collect();
    h
}

fn palette(h: &mut WidgetHostNative, mode: PaletteMode, text: &str) {
    h.apply_toggle_command_palette(mode);
    for c in text.chars() {
        h.palette_text(c);
    }
}

const THEMES: [(ThemeMode, &str); 2] = [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")];

#[test]
#[ignore]
fn chrome_proof_sheets() {
    let en = Locale::EnUs;
    for density in ChromeDensity::ALL {
        for (theme, suffix) in THEMES {
            let name = |what: &str| format!("{what}-{}-{suffix}", density.id());
            let mut h = editor(theme, density, en);
            shoot_at(&mut h, &name("main"), W, H);
            h.editor_state_mut().editor_ui.document_dirty = true;
            h.editor_state_mut().tool = Tool::Ellipse;
            h.editor_state_mut().editor_ui.shape_picker.open = true;
            shoot_at(&mut h, &name("rail-shapes"), W, H);
            let mut h = editor(theme, density, en);
            select(&mut h, "start");
            shoot_at(&mut h, &name("inspector-short"), W, H);
            h.editor_state_mut().editor_ui.sidebar_open = true;
            h.editor_state_mut().editor_ui.slides_panel.tab = de_editor_core::LeftPanelTab::Layers;
            shoot_at(&mut h, &name("wide-both-panels"), 1710.0, 1000.0);
            let mut h = editor(theme, density, en);
            select(&mut h, "shape");
            shoot_at(&mut h, &name("inspector-long"), W, 720.0);
            let mut h = editor(theme, density, en);
            select(&mut h, "start");
            h.editor_state_mut().editor_ui.effect_add_picker_open = true;
            shoot_at(&mut h, &name("inspector-menu"), W, H);
            let mut h = editor(theme, density, en);
            select(&mut h, "start");
            shoot_at(&mut h, &name("narrow-editor"), 640.0, 600.0);
            for (what, query) in [
                ("palette-empty", ""),
                ("palette-typed", "com"),
                ("palette-none", "zzqx"),
            ] {
                let mut h = editor(theme, density, en);
                select(&mut h, "start");
                palette(&mut h, PaletteMode::Commands, query);
                shoot_at(&mut h, &name(what), W, H);
            }
            let mut h = editor(theme, density, en);
            palette(&mut h, PaletteMode::FindLayers, "start");
            shoot_at(&mut h, &name("palette-find"), W, H);
            shoot_at(&mut home(theme, density, en, 0), &name("home-empty"), W, H);
            shoot_at(&mut home(theme, density, en, 4), &name("home-recent"), W, H);
            let mut h = home(theme, density, en, 5);
            h.editor_state_mut().editor_ui.home.recent_view = RecentView::List;
            shoot_at(&mut h, &name("home-list"), W, H);
            shoot_at(
                &mut home(theme, density, en, 5),
                &name("home-narrow"),
                860.0,
                700.0,
            );
        }
    }
}

/// One sheet per locale and density: Home, the palette and the editor with
/// two inspectors, stacked.
#[test]
#[ignore]
fn chrome_proof_locales() {
    for density in ChromeDensity::ALL {
        for locale in Locale::ALL {
            let dark = ThemeMode::Dark;
            let mut start = editor(dark, density, locale);
            select(&mut start, "start");
            let mut shape = editor(dark, density, locale);
            select(&mut shape, "shape");
            let mut typed = editor(dark, density, locale);
            select(&mut typed, "start");
            palette(&mut typed, PaletteMode::Commands, "com");
            let mut shots = [home(dark, density, locale, 4), typed, start, shape];
            let (cw, ch) = ((W * DPI) as i32, (H * DPI) as i32);
            let mut sheet =
                skia_safe::surfaces::raster_n32_premul((cw * 2, ch * 2)).expect("sheet surface");
            for (at, h) in shots.iter_mut().enumerate() {
                let shot = painted(h, W, H).image_snapshot();
                let (x, y) = ((at as i32 % 2) * cw, (at as i32 / 2) * ch);
                sheet.canvas().draw_image(shot, (x, y), None);
            }
            save(&mut sheet, &format!("locale-{locale:?}-{}", density.id()));
        }
    }
}
