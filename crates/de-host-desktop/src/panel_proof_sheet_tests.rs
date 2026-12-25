//! Proof sheets for the left panel (#402): every tab, the page list over a
//! deep layer tree, the chat in the Agent tab, both side cards, a narrow
//! window and all 15 locales, in both densities and themes.
//! Ignored by default because they write files; run with
//!
//!   DE_PROOF_DIR=/tmp/proof cargo test -p de-host-desktop panel_proof -- --ignored

use super::{host, painted, save, shoot_at, DPI, H, W};
use de_editor_core::agent_settings::AgentProvider;
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::editor_ui_state::ThemeMode;
use de_editor_core::{
    ChatActivity, ChatActivityStatus, ChatMessage, LeftPanelTab, ModelEntry, NodeId,
};
use de_host_native::WidgetHostNative;
use de_i18n::Locale;

const PLANNER: &str = r##"{"version":"1.0.0","pages":[
 {"id":"p1","name":"Home","children":[
  {"type":"frame","id":"landing","name":"Landing","x":0,"y":0,"width":600,"height":440,
   "fill":[{"type":"solid","color":"#f6f6f4"}],"children":[
    {"type":"frame","id":"hero","name":"Hero","x":48,"y":44,"width":504,"height":114,"children":[
     {"type":"text","id":"title","name":"Headline","x":0,"y":0,"content":"Plan your week in one view",
      "fontSize":30,"fontWeight":800,"fill":[{"type":"solid","color":"#17181c"}]},
     {"type":"text","id":"sub","name":"Subline","x":0,"y":46,"content":"Calendar, tasks and notes in the same place.",
      "fontSize":14,"fill":[{"type":"solid","color":"#5c5f69"}]},
     {"type":"frame","id":"start","name":"Start button","x":0,"y":78,"width":94,"height":36,"cornerRadius":8,
      "fill":[{"type":"solid","color":"#17181c"}],"children":[
       {"type":"text","id":"label","name":"Label","x":14,"y":10,"content":"Start free","fontSize":13,
        "fill":[{"type":"solid","color":"#ffffff"}]}]},
     {"type":"ref","id":"demo","name":"Demo button","ref":"button","x":102,"y":78}]},
    {"type":"frame","id":"week","name":"Week preview","x":48,"y":178,"width":504,"height":214,"cornerRadius":10,
     "fill":[{"type":"solid","color":"#ffffff"}],"children":[
      {"type":"frame","id":"calendar","name":"Calendar","reusable":true,"x":0,"y":0,"width":300,"height":100},
      {"type":"frame","id":"events","name":"Events","x":10,"y":110,"width":200,"height":60,"children":[
       {"type":"rectangle","id":"e1","name":"Kickoff","x":0,"y":0,"width":90,"height":40,
        "fill":[{"type":"solid","color":"#cfe0ff"}]}]}]},
    {"type":"frame","id":"footer","name":"Footer","visible":false,"x":0,"y":400,"width":600,"height":40,"children":[
     {"type":"text","id":"legal","name":"Legal","x":0,"y":0,"content":"Legal"}]}]},
  {"type":"frame","id":"tablet","name":"Landing, tablet","x":700,"y":0,"width":300,"height":400,
   "fill":[{"type":"solid","color":"#ffffff"}],"children":[
    {"type":"text","id":"t1","name":"Title","x":20,"y":20,"content":"Tablet"}]},
  {"type":"frame","id":"button","name":"Button","reusable":true,"x":700,"y":440,"width":104,"height":36,"cornerRadius":8,
   "fill":[{"type":"solid","color":"#ecedef"}],"children":[
    {"type":"text","id":"bl","name":"Label","x":14,"y":10,"content":"See a demo","fontSize":13}]},
  {"type":"note","id":"ideas","name":"Copy ideas","content":"Shorter headline?","x":0,"y":480,"width":240,"height":120}]},
 {"id":"p2","name":"Pricing","children":[
  {"type":"frame","id":"plans","name":"Pricing","x":0,"y":0,"width":600,"height":400},
  {"type":"frame","id":"plans2","name":"Pricing, phone","x":700,"y":0,"width":300,"height":400}]},
 {"id":"p3","name":"Sign up","children":[
  {"type":"frame","id":"signup","name":"Sign up","x":0,"y":0,"width":400,"height":400}]},
 {"id":"p4","name":"Components","children":[]}
]}"##;

fn planner(theme: ThemeMode, density: ChromeDensity, locale: Locale) -> WidgetHostNative {
    let mut h = host(theme);
    let document = jian_ops_schema::load_str(PLANNER)
        .expect("proof fixture parses")
        .value;
    h.install_imported_state(de_editor_core::EditorState::from_document(document));
    let state = h.editor_state_mut();
    state.viewport.pan_x = 480.0;
    state.viewport.pan_y = 150.0;
    let ui = &mut state.editor_ui;
    ui.home.hide();
    ui.agent_settings_open = false;
    ui.theme_mode = theme;
    ui.locale = locale;
    ui.set_chrome_density(density);
    ui.sidebar_open = false;
    ui.file_name_display = Some("Weekly planner".into());
    ui.agent_settings.connected[AgentProvider::ClaudeCode.index()] = true;
    state.chat.discovered_models = vec![ModelEntry::new(
        AgentProvider::ClaudeCode,
        "claude-opus-5-6",
        "Opus 5.6",
    )];
    state.rebuild_chat_models();
    state.chat.available_models = state.chat.discovered_models.clone();
    state.chat.selected_model = 0;
    h
}

/// Open the panel on `tab`, the way the user does.
fn open(h: &mut WidgetHostNative, tab: LeftPanelTab) {
    let ui = &mut h.editor_state_mut().editor_ui;
    ui.sidebar_open = true;
    ui.slides_panel.tab = tab;
    if tab == LeftPanelTab::Chat {
        ui.enter_chat_tab();
    }
}

fn select(h: &mut WidgetHostNative, id: &str) {
    h.editor_state_mut().set_single_selection(NodeId::new(id));
}

/// The tree as the design draws it: some branches open, one row hovered.
fn deep_tree(h: &mut WidgetHostNative) {
    open(h, LeftPanelTab::Layers);
    select(h, "start");
    let ui = &mut h.editor_state_mut().editor_ui;
    for id in ["start", "events", "footer", "tablet", "button"] {
        ui.collapsed_layers.insert(NodeId::new(id));
    }
    ui.hovered_layer_id = Some(NodeId::new("start"));
}

fn step(title: &str, status: ChatActivityStatus) -> ChatActivity {
    ChatActivity {
        id: title.into(),
        title: title.into(),
        detail: None,
        status,
        content_offset: None,
    }
}

fn talk(h: &mut WidgetHostNative, working: bool) {
    open(h, LeftPanelTab::Chat);
    let chat = &mut h.editor_state_mut().chat;
    chat.title = "Pricing section".into();
    chat.messages.push(ChatMessage::user(
        "Add a pricing section with three plans. Use the plan card we already have.",
    ));
    let mut reply = ChatMessage::assistant(
        "I added Starter, Team and Business as linked instances of Plan card. \
         Change the component once and all three follow.",
    );
    reply.activities = vec![
        step("Created Pricing section", ChatActivityStatus::Done),
        step("Placed 3 Plan card instances", ChatActivityStatus::Done),
        step(
            "Bound colours to tokens",
            if working {
                ChatActivityStatus::Running
            } else {
                ChatActivityStatus::Done
            },
        ),
    ];
    reply.streaming = working;
    chat.messages.push(reply);
}

#[test]
#[ignore]
fn panel_proof_sheets() {
    for density in ChromeDensity::ALL {
        for (theme, suffix) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
            let shoot = |name: &str, w: f32, h: f32, set_up: &dyn Fn(&mut WidgetHostNative)| {
                let mut board = planner(theme, density, Locale::EnUs);
                set_up(&mut board);
                let file = format!("{name}-{}-{suffix}", density.id());
                // Labels and thumbnails settle on the first frames.
                let _ = painted(&mut board, w, h);
                shoot_at(&mut board, &file, w, h);
            };
            shoot("closed", W, H, &|_| {});
            for (name, tab) in [
                ("agent", LeftPanelTab::Chat),
                ("layers", LeftPanelTab::Layers),
                ("components", LeftPanelTab::Components),
                ("images", LeftPanelTab::Images),
                ("slides", LeftPanelTab::Slides),
            ] {
                shoot(name, W, H, &|h| open(h, tab));
            }
            shoot("layers-deep", W, H, &deep_tree);
            shoot("agent-conversation", W, H, &|h| {
                talk(h, false);
                select(h, "demo");
            });
            shoot("agent-working", W, H, &|h| talk(h, true));
            shoot("both-panels", 1710.0, 1000.0, &deep_tree);
            shoot("narrow-closed", 640.0, 600.0, &|_| {});
            shoot("narrow-open", 640.0, 600.0, &|h| {
                open(h, LeftPanelTab::Layers)
            });
            shoot("narrow-agent", 640.0, 600.0, &|h| talk(h, false));
        }
        locale_sheet(density);
    }
}

/// The panel in every locale: each tab, one column per tab.
fn locale_sheet(density: ChromeDensity) {
    const CELL_W: f32 = 380.0;
    const CELL_H: f32 = 420.0;
    let tabs = [
        LeftPanelTab::Chat,
        LeftPanelTab::Layers,
        LeftPanelTab::Components,
        LeftPanelTab::Images,
        LeftPanelTab::Slides,
    ];
    let size = (
        (CELL_W * DPI) as i32 * tabs.len() as i32,
        (CELL_H * DPI) as i32 * Locale::ALL.len() as i32,
    );
    let mut sheet = skia_safe::surfaces::raster_n32_premul(size).expect("raster surface");
    for (row, locale) in Locale::ALL.into_iter().enumerate() {
        for (column, tab) in tabs.into_iter().enumerate() {
            let mut h = planner(ThemeMode::Dark, density, locale);
            open(&mut h, tab);
            let _ = painted(&mut h, 900.0, CELL_H);
            let window = painted(&mut h, 900.0, CELL_H).image_snapshot();
            let from = skia_safe::Rect::from_xywh(0.0, 0.0, CELL_W * DPI, CELL_H * DPI);
            let to = skia_safe::Rect::from_xywh(
                column as f32 * CELL_W * DPI,
                row as f32 * CELL_H * DPI,
                CELL_W * DPI,
                CELL_H * DPI,
            );
            sheet.canvas().draw_image_rect(
                &window,
                Some((&from, skia_safe::canvas::SrcRectConstraint::Strict)),
                to,
                &skia_safe::Paint::default(),
            );
        }
    }
    save(&mut sheet, &format!("locales-{}", density.id()));
}
