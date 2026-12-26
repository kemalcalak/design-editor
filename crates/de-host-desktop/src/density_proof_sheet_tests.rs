//! Proof sheets for the chrome density (#402): the General settings page and
//! the property panel in Compact and Comfortable, English and German.
//! Ignored by default because they write files; run with
//!
//!   DE_PROOF_DIR=/tmp/proof cargo test -p de-host-desktop density_proof -- --ignored

use super::{host, shoot};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::editor_ui_state::ThemeMode;
use de_editor_core::NodeId;
use de_i18n::Locale;

const BOARD: &str = r##"{"version":"1.0.0","children":[
 {"type":"frame","id":"card","name":"Start button","x":60,"y":120,"width":300,"height":200,
  "layout":"horizontal","gap":8,"padding":[10,16],"cornerRadius":8,
  "fill":[{"type":"solid","color":"#ffffff"}],
  "stroke":{"thickness":2,"fill":[{"type":"solid","color":"#3355ff"}]},
  "effects":[{"type":"shadow","offsetX":0,"offsetY":4,"blur":12,"spread":0,"color":"#00000040"}],
  "children":[{"type":"text","id":"title","name":"Title","content":"Plan your week","fontSize":24,
   "fill":[{"type":"solid","color":"#17181c"}]}]},
 {"type":"rectangle","id":"sky","name":"Sky","x":60,"y":380,"width":200,"height":120,"cornerRadius":12,
  "fill":[{"type":"linear_gradient","angle":90,
   "stops":[{"offset":0,"color":"#3355ff"},{"offset":0.5,"color":"#88aaff"},{"offset":1,"color":"#ffffff"}]}]},
 {"type":"frame","id":"pm","name":"variant=primary, size=md","reusable":true,"x":420,"y":120,"width":120,"height":40,
  "componentProperties":{"label":{"type":"text","bind":[{"node":"pm-label","field":"content"}]}},
  "children":[{"type":"text","id":"pm-label","name":"Label","content":"Button"}]},
 {"type":"frame","id":"gm","name":"variant=ghost, size=md","reusable":true,"x":420,"y":200,"width":120,"height":40,
  "componentProperties":{"label":{"type":"text","bind":[{"node":"gm-label","field":"content"}]}},
  "children":[{"type":"text","id":"gm-label","name":"Label","content":"Button"}]},
 {"type":"ref","id":"instance","name":"Save","ref":"pm","x":420,"y":300,"props":{"label":"Save"}}
]}"##;

#[test]
#[ignore]
fn density_proof_sheets() {
    let document = jian_ops_schema::load_str(BOARD)
        .expect("proof fixture parses")
        .value;
    // The Density row's description, in the shipped faces.
    for locale in Locale::ALL {
        let mut h = host(ThemeMode::Dark);
        let ui = &mut h.editor_state_mut().editor_ui;
        ui.locale = locale;
        ui.agent_settings.tab = de_editor_core::AgentSettingsTab::General;
        shoot(&mut h, &format!("settings-locale-{locale:?}"));
    }
    for density in ChromeDensity::ALL {
        for (theme, suffix) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
            let mut h = host(theme);
            let ui = &mut h.editor_state_mut().editor_ui;
            ui.agent_settings.tab = de_editor_core::AgentSettingsTab::General;
            ui.set_chrome_density(density);
            shoot(&mut h, &format!("settings-{}-{suffix}", density.id()));
        }
        for locale in [Locale::EnUs, Locale::De] {
            for id in ["card", "title", "sky", "instance"] {
                let mut h = host(ThemeMode::Dark);
                h.install_imported_state(de_editor_core::EditorState::from_document(
                    document.clone(),
                ));
                let state = h.editor_state_mut();
                state.editor_ui.home.hide();
                state.editor_ui.agent_settings_open = false;
                state.editor_ui.theme_mode = ThemeMode::Dark;
                state.editor_ui.locale = locale;
                state.editor_ui.set_chrome_density(density);
                state.set_single_selection(NodeId::new(id));
                shoot(&mut h, &format!("panel-{id}-{}-{locale:?}", density.id()));
            }
        }
    }
}
