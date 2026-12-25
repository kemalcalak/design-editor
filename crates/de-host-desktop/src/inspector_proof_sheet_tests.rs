//! Proof sheets for the property panel (#402): one selection per kind of
//! inspector in both densities and themes, a narrow window, and all 15
//! locales.
//! Ignored by default because they write files; run with
//!
//!   DE_PROOF_DIR=/tmp/proof cargo test -p de-host-desktop inspector_proof -- --ignored

use super::{host, painted, save, shoot_at, DPI};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::editor_ui_state::ThemeMode;
use de_editor_core::NodeId;
use de_host_native::WidgetHostNative;
use de_i18n::Locale;

const BOARD: &str = r##"{"version":"1.0.0",
 "variables":{"ink":{"type":"color","value":"#17181c"},"surface":{"type":"color","value":"#ffffff"}},
 "children":[
 {"type":"frame","id":"landing","name":"Landing","x":0,"y":0,"width":520,"height":440,"clipContent":true,
  "fill":[{"type":"solid","color":"#f6f6f4"}],"children":[
   {"type":"text","id":"title","name":"Headline","x":40,"y":40,"content":"Plan your week","fontSize":30,"fontWeight":800,
    "fill":[{"type":"solid","color":"$ink"}]},
   {"type":"frame","id":"start","name":"Start button","x":40,"y":120,"width":"fit_content","height":"fit_content",
    "layout":"horizontal","gap":8,"padding":[10,16],"cornerRadius":8,"alignItems":"center","justifyContent":"center",
    "fill":[{"type":"solid","color":"$ink"}],"children":[
     {"type":"text","id":"label","name":"Label","content":"Start free","fontSize":13,
      "fill":[{"type":"solid","color":"#ffffff"}]}]},
   {"type":"image","id":"photo","name":"Calendar photo","x":40,"y":190,"width":160,"height":100,"src":"missing.png"},
   {"type":"icon_font","id":"bell","name":"Reminder","x":230,"y":190,"width":24,"height":24,
    "iconFontFamily":"lucide","iconFontName":"bell","fill":[{"type":"solid","color":"#17181c"}]},
   {"type":"rectangle","id":"shape","name":"Event","x":280,"y":190,"width":160,"height":90,"cornerRadius":[12,12,4,4],
    "rotation":4,"opacity":0.8,"blendMode":"multiply",
    "fill":[{"type":"solid","color":"#cfe0ff"},{"type":"linear_gradient","angle":90,
     "stops":[{"offset":0,"color":"#3355ff"},{"offset":1,"color":"#ffffff"}]}],
    "stroke":{"thickness":2,"align":"inside","fill":[{"type":"solid","color":"#3355ff"}]},
    "effects":[{"type":"shadow","offsetX":0,"offsetY":4,"blur":12,"spread":0,"color":"#00000040"}]}]},
 {"type":"frame","id":"button","name":"Button","reusable":true,"x":560,"y":0,"width":104,"height":36,
  "fill":[{"type":"solid","color":"#ecedef"}],"children":[
   {"type":"text","id":"button-label","name":"Label","x":14,"y":10,"content":"Choose","fontSize":13}]},
 {"type":"frame","id":"users","name":"Users","reusable":true,"x":560,"y":60,"width":16,"height":16,"children":[]},
 {"type":"frame","id":"bolt","name":"Bolt","reusable":true,"x":600,"y":60,"width":16,"height":16,"children":[]},
 {"type":"frame","id":"plan","name":"Plan card","reusable":true,"x":560,"y":100,"width":220,"height":160,
  "layout":"vertical","gap":8,"padding":16,"cornerRadius":10,"fill":[{"type":"solid","color":"#ffffff"}],
  "componentProperties":{
   "title":{"type":"text","default":"Starter","bind":[{"node":"plan-title","field":"content"}]},
   "icon":{"type":"instance","default":"users","preferred":["users","bolt"],"bind":[{"node":"plan-icon","field":"ref"}]},
   "badge":{"type":"boolean","default":true,"bind":[{"node":"plan-badge","field":"visible"}]},
   "actions":{"type":"slot","bind":[{"node":"plan-actions","field":"children"}]},
   "footer":{"type":"slot","bind":[{"node":"plan-footer","field":"children"}]}},
  "children":[
   {"type":"ref","id":"plan-icon","name":"Icon","ref":"users"},
   {"type":"text","id":"plan-title","name":"Title","content":"Starter","fontSize":18},
   {"type":"text","id":"plan-badge","name":"Badge","content":"Popular","fontSize":11},
   {"type":"frame","id":"plan-actions","name":"Actions","layout":"vertical","slot":["button"],"children":[]},
   {"type":"frame","id":"plan-footer","name":"Footer","width":100,"height":16,"children":[
    {"type":"text","id":"plan-note","name":"Note","content":"Billed monthly","fontSize":10}]}]},
 {"type":"ref","id":"team","name":"Team plan","ref":"plan","x":560,"y":300,"props":{"title":"Team"}},
 {"type":"frame","id":"solid","name":"style=solid, size=md","reusable":true,"x":820,"y":100,"width":120,"height":40,
  "componentProperties":{"label":{"type":"text","bind":[{"node":"solid-label","field":"content"}]}},
  "children":[{"type":"text","id":"solid-label","name":"Label","content":"Button"}]},
 {"type":"frame","id":"ghost","name":"style=ghost, size=md","reusable":true,"x":820,"y":160,"width":120,"height":40,
  "componentProperties":{"label":{"type":"text","bind":[{"node":"ghost-label","field":"content"}]}},
  "children":[{"type":"text","id":"ghost-label","name":"Label","content":"Button"}]},
 {"type":"ref","id":"save","name":"Save","ref":"solid","x":820,"y":300,"props":{"label":"Save"}}
]}"##;

fn select(h: &mut WidgetHostNative, ids: &[&str]) {
    let state = h.editor_state_mut();
    state.clear_selection();
    for (at, id) in ids.iter().enumerate() {
        if at == 0 {
            state.set_single_selection(NodeId::new(*id));
        } else {
            state.toggle_selection(NodeId::new(*id));
        }
    }
}

fn board(theme: ThemeMode, density: ChromeDensity, locale: Locale) -> WidgetHostNative {
    let mut h = host(theme);
    let document = jian_ops_schema::load_str(BOARD)
        .expect("proof fixture parses")
        .value;
    h.install_imported_state(de_editor_core::EditorState::from_document(document));
    select(&mut h, &["solid", "ghost"]);
    let state = h.editor_state_mut();
    let combined = state.combine_selected_as_variants();
    assert!(matches!(combined, Some(Ok(_))), "two variants of one set");
    state.set_single_selection(NodeId::new("team"));
    for _ in 0..2 {
        assert!(state.add_to_selected_slot(0, 0), "the slot takes a button");
    }
    state.viewport.pan_x = 100.0;
    state.viewport.pan_y = 150.0;
    let ui = &mut state.editor_ui;
    ui.home.hide();
    ui.agent_settings_open = false;
    ui.theme_mode = theme;
    ui.locale = locale;
    ui.set_chrome_density(density);
    ui.sidebar_open = false;
    ui.file_name_display = Some("Weekly planner".into());
    h
}

/// Every kind of inspector: its name and what it takes to show it.
const STATES: [(&str, &[&str]); 12] = [
    ("frame", &["landing"]),
    ("auto-layout", &["start"]),
    ("text", &["title"]),
    ("image", &["photo"]),
    ("icon", &["bell"]),
    ("shape", &["shape"]),
    ("instance", &["team"]),
    ("instance-variants", &["save"]),
    ("component", &["plan"]),
    ("bound-child", &["plan-title"]),
    ("multi", &["start", "shape", "title"]),
    ("page", &[]),
];

/// The right 300 px of a tall window, one column per selection.
fn columns(theme: ThemeMode, density: ChromeDensity, locale: Locale, ids: &[&[&str]], name: &str) {
    const COLUMN: f32 = 300.0;
    let (w, height) = (1000.0, 1000.0);
    let mut sheet = skia_safe::surfaces::raster_n32_premul((
        (COLUMN * DPI) as i32 * ids.len() as i32,
        (height * DPI) as i32,
    ))
    .expect("sheet surface");
    for (at, id) in ids.iter().enumerate() {
        let mut h = board(theme, density, locale);
        select(&mut h, id);
        let shot = painted(&mut h, w, height).image_snapshot();
        let from = skia_safe::Rect::from_xywh((w - COLUMN) * DPI, 0.0, COLUMN * DPI, height * DPI);
        let to =
            skia_safe::Rect::from_xywh(at as f32 * COLUMN * DPI, 0.0, COLUMN * DPI, height * DPI);
        sheet.canvas().draw_image_rect(
            shot,
            Some((&from, skia_safe::canvas::SrcRectConstraint::Strict)),
            to,
            &skia_safe::Paint::default(),
        );
    }
    save(&mut sheet, name);
}

#[test]
#[ignore]
fn inspector_proof_sheets() {
    for density in ChromeDensity::ALL {
        for (theme, suffix) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
            for (name, ids) in STATES {
                let mut h = board(theme, density, Locale::EnUs);
                select(&mut h, ids);
                shoot_at(
                    &mut h,
                    &format!("{name}-{}-{suffix}", density.id()),
                    1100.0,
                    1000.0,
                );
            }
            // The same panels side by side, six to a sheet.
            for (at, states) in STATES.chunks(6).enumerate() {
                let ids: Vec<&[&str]> = states.iter().map(|(_, ids)| *ids).collect();
                let name = format!("sheet{}-{}-{suffix}", at + 1, density.id());
                columns(theme, density, Locale::EnUs, &ids, &name);
            }
            let mut h = board(theme, density, Locale::EnUs);
            select(&mut h, &["start"]);
            shoot_at(
                &mut h,
                &format!("narrow-{}-{suffix}", density.id()),
                640.0,
                600.0,
            );
        }
    }
}

#[test]
#[ignore]
fn inspector_proof_locales() {
    for density in ChromeDensity::ALL {
        for locale in Locale::ALL {
            columns(
                ThemeMode::Dark,
                density,
                locale,
                &[
                    &["start"],
                    &["title"],
                    &["shape"],
                    &["team"],
                    &["photo"],
                    &["plan"],
                ],
                &format!("locale-{locale:?}-{}", density.id()),
            );
        }
    }
}
