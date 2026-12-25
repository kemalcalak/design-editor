//! The property panel in both densities (#402): what Compact changes, and
//! that paint and hit-test keep reading the same metrics in each.

use super::property_panel::{PropertyPanel, PropertyPanelAction};
use super::property_panel_sections as sections;
use super::property_panel_test_support::{chrome_width, state_from};
use crate::widgets::{PaintCx, Widget};
use crate::{Color, Point2D, Rect, RenderBackend, TextLayout};
use de_editor_core::chrome_metrics::ChromeDensity;
use de_editor_core::{EditorState, NodeId, PropertyFocus, PropertyTab};
use de_i18n::Locale;

const PANEL: Rect = Rect {
    origin: Point2D { x: 0.0, y: 0.0 },
    size: Point2D {
        x: 272.0,
        y: 2600.0,
    },
};

/// One node of every kind the inspector has a section for.
const DOC: &str = r##"{"version":"1.0.0","children":[
 {"type":"frame","id":"frame","name":"Card","x":0,"y":0,"width":300,"height":200,"layout":"vertical","gap":8,
  "padding":12,"cornerRadius":[4,8,12,16],
  "fill":[{"type":"solid","color":"#ffffff"},{"type":"solid","color":"#ff0000","opacity":0.5}],
  "stroke":{"thickness":2,"fill":[{"type":"solid","color":"#111111"}]},
  "effects":[{"type":"shadow","offsetX":0,"offsetY":2,"blur":8,"spread":0,"color":"#00000040"},{"type":"background_blur","radius":8}],
  "events":{"onTap":[{"push":"\"/home\""}]},
  "children":[{"type":"text","id":"in","content":"Inside","fontSize":14}]},
 {"type":"frame","id":"grid","x":0,"y":300,"width":300,"height":200,"layout":"grid","columns":3,"rows":2,
  "fill":[{"type":"linear_gradient","angle":45,"stops":[{"offset":0,"color":"#ff0000"},{"offset":0.5,"color":"#00ff00"},{"offset":1,"color":"#0000ff"}]}]},
 {"type":"text","id":"text","content":"Hello","x":400,"y":0,"width":200,"height":40,"fontSize":16,
  "fill":[{"type":"solid","color":"#111111"}]},
 {"type":"image","id":"image","x":400,"y":100,"width":320,"height":180,"src":"poster.png",
  "video":{"src":"https://cdn.example/hero.mp4","autoplay":true,"loop":true,"muted":true}},
 {"type":"ellipse","id":"ellipse","x":400,"y":300,"width":80,"height":80,"startAngle":0,"sweepAngle":180,"innerRadius":0.5,
  "fill":[{"type":"mesh_gradient","cols":2,"rows":2,"stops":[{"row":0,"col":0,"color":"#ff0000"},{"row":0,"col":1,"color":"#00ff00"},{"row":1,"col":0,"color":"#0000ff"},{"row":1,"col":1,"color":"#ffff00"}]}]},
 {"type":"polygon","id":"polygon","x":500,"y":300,"width":80,"height":80,"polygonCount":5,
  "fill":[{"type":"solid","color":"#112233"}]},
 {"type":"rectangle","id":"shader","x":500,"y":400,"width":80,"height":80,"cornerRadius":8,
  "fill":[{"type":"shader","sksl":"uniform float uScale; uniform float2 uDir; layout(color) uniform half4 uTint; half4 main(float2 p) { return uTint; }",
   "uniforms":{"uScale":1,"uDir":[0,1],"uTint":"#ff0000"}}]},
 {"type":"rectangle","id":"picture","x":600,"y":400,"width":80,"height":80,
  "fill":[{"type":"image","url":"a.png","mode":"fill"}]},
 {"type":"path","id":"path","x":600,"y":300,"width":80,"height":80,"d":"M0 0L80 0L80 80","fillRule":"evenodd",
  "fill":[{"type":"solid","color":"#112233"}],
  "stroke":{"thickness":2,"dashPattern":[4,2],"cap":"round","join":"miter","fill":[{"type":"solid","color":"#111111"}]}},
 {"type":"line","id":"line","x":0,"y":0,"x2":100,"y2":0,"stroke":{"thickness":2,"fill":[{"type":"solid","color":"#111111"}]}},
 {"type":"icon_font","id":"icon","iconFontName":"star","iconFontFamily":"lucide","width":24,"height":24},
 {"type":"text_input","id":"input","x":24,"y":32,"width":220,"height":40,"placeholder":"Email"},
 {"type":"slider","id":"slider","x":24,"y":82,"width":220,"height":40},
 {"type":"checkbox","id":"checkbox","x":24,"y":132,"width":20,"height":20,"checked":true},
 {"type":"note","id":"note","x":480,"y":140,"width":240,"height":170,"content":"Open questions"},
 {"type":"prompt","id":"prompt","x":760,"y":140,"width":260,"height":190,"content":"Write headlines","model":"claude-opus"},
 {"type":"browser","id":"browser","x":0,"y":900,"width":375,"height":600,"url":"https://example.com"},
 {"type":"script","id":"script","width":200,"height":100,
  "script":"/** @input bars: number = 5\n * @input stacked: boolean = true\n * @input mode: enum(a, b)\n * @input accent: color */\nreturn [];"},
 {"type":"frame","id":"pm","name":"variant=primary, size=md","reusable":true,"width":120,"height":40,
  "componentProperties":{"label":{"type":"text","bind":[{"node":"pm-label","field":"content"}]},
    "body":{"type":"slot","bind":[{"node":"pm-body","field":"children"}]}},
  "children":[{"type":"text","id":"pm-label","name":"Label","content":"Button"},{"type":"frame","id":"pm-body","name":"Body"}]},
 {"type":"frame","id":"gm","name":"variant=ghost, size=md","reusable":true,"width":120,"height":40,
  "componentProperties":{"label":{"type":"text","bind":[{"node":"gm-label","field":"content"}]}},
  "children":[{"type":"text","id":"gm-label","name":"Label","content":"Button"}]},
 {"type":"ref","id":"instance","ref":"pm","x":300,"y":0,"props":{"label":"Save"}}
]}"##;

const NODES: &[&str] = &[
    "frame", "grid", "text", "image", "ellipse", "polygon", "shader", "picture", "path", "line",
    "icon", "input", "slider", "checkbox", "note", "prompt", "browser", "script", "pm", "pm-label",
    "instance",
];

fn state() -> EditorState {
    let mut state = state_from(DOC);
    state.editor_ui.agent_settings.experimental_features_enabled = true;
    state
}

/// Every panel the tests walk: one per node kind, then the frame with each
/// optional part open, the Scale tool and the Code view.
fn panels(setup: impl Fn(&mut EditorState)) -> Vec<(String, PropertyPanel)> {
    let built = |edit: &dyn Fn(&mut EditorState)| {
        let mut state = state();
        setup(&mut state);
        edit(&mut state);
        PropertyPanel::for_selection(&state).expect("panel builds")
    };
    let select =
        |id: &'static str| move |s: &mut EditorState| s.set_single_selection(NodeId::new(id));
    let mut out: Vec<(String, PropertyPanel)> = NODES
        .iter()
        .map(|id| (id.to_string(), built(&select(id))))
        .collect();
    let mut open = |name: &str, id: &'static str, edit: &dyn Fn(&mut PropertyPanel)| {
        let mut panel = built(&select(id));
        edit(&mut panel);
        out.push((name.to_string(), panel));
    };
    open("frame corners", "frame", &|p| p.corner_expand_open = true);
    open("menu: frame fill menu", "frame", &|p| {
        p.fill_menu_open = Some(0)
    });
    open("menu: frame fill type", "frame", &|p| {
        p.fill_type_picker.open = true
    });
    open("frame export", "frame", &|p| p.export_section_open = true);
    open("menu: frame align", "frame", &|p| {
        p.layout_align_popover_open = true
    });
    open("menu: frame effects menu", "frame", &|p| {
        p.effect_add_picker_open = true
    });
    open("frame stroke axis", "frame", &|p| {
        p.stroke_edit_mode = de_editor_core::PaddingEditMode::Axis
    });
    open("menu: frame stroke mode", "frame", &|p| {
        p.stroke_mode_popover_open = true
    });
    open("frame stroke sides", "frame", &|p| {
        p.stroke_edit_mode = de_editor_core::PaddingEditMode::Individual
    });
    open("menu: text fonts", "text", &|p| p.font_picker.open = true);
    open("menu: text weights", "text", &|p| {
        p.font_weight_picker_open = true
    });
    open("menu: picture popover", "picture", &|p| {
        p.image_fill_popover_open = true
    });
    open("instance picker", "instance", &|p| {
        p.instance_component_picker_open = true
    });
    open("menu: image search", "image", &|p| {
        p.image_panel.search_open = true
    });
    open("menu: image generate", "image", &|p| {
        p.image_panel.generate_open = true
    });
    out.push(("scale".into(), {
        built(&|s| {
            s.set_single_selection(NodeId::new("frame"));
            s.tool = de_editor_core::Tool::Scale;
        })
    }));
    out.push(("code".into(), {
        built(&|s| {
            s.set_single_selection(NodeId::new("frame"));
            s.editor_ui.property_tab = PropertyTab::Code;
        })
    }));
    out
}

/// Every call that puts something on screen, in paint order.
#[derive(Debug, Clone, PartialEq)]
enum Op {
    Fill(Rect, f32, Color),
    Stroke(Rect, f32, Color, f32),
    Text(String, String, Point2D),
    Icon(String, Point2D, f32, Color, f32),
}

#[derive(Default)]
struct OpLog(Vec<Op>);

impl RenderBackend for OpLog {
    fn begin_frame(&mut self) {}
    fn end_frame(&mut self) {}
    fn fill_rect(&mut self, rect: Rect, color: Color) {
        self.0.push(Op::Fill(rect, 0.0, color));
    }
    fn stroke_rect(&mut self, rect: Rect, color: Color, width: f32) {
        self.0.push(Op::Stroke(rect, 0.0, color, width));
    }
    fn draw_text(&mut self, layout: &TextLayout, origin: Point2D) {
        let text = layout.runs().iter().map(|r| r.content.as_str()).collect();
        self.0.push(Op::Text(text, format!("{layout:?}"), origin));
    }
    fn clip_rect(&mut self, _: Rect) {}
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: Point2D) {}
    fn stroke_line(&mut self, _: Point2D, _: Point2D, _: Color, _: f32) {}
    fn fill_round_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        self.0.push(Op::Fill(rect, radius, color));
    }
    fn stroke_round_rect(&mut self, rect: Rect, radius: f32, color: Color, width: f32) {
        self.0.push(Op::Stroke(rect, radius, color, width));
    }
    fn stroke_svg_path(&mut self, d: &str, at: Point2D, size: f32, color: Color, width: f32) {
        self.0.push(Op::Icon(d.to_owned(), at, size, color, width));
    }
    fn resize(&mut self, _: u32, _: u32) {}
    fn dpi_scale(&self) -> f32 {
        1.0
    }
}

fn painted(panel: &PropertyPanel) -> Vec<Op> {
    let mut log = OpLog::default();
    {
        let mut cx = PaintCx { backend: &mut log };
        panel.paint(&mut cx, PANEL);
        panel.paint_overlays(&mut cx, PANEL);
    }
    log.0
}

fn panels_in(density: ChromeDensity, locale: Locale) -> Vec<(String, PropertyPanel)> {
    panels(|state| {
        state.editor_ui.chrome_density = density;
        state.editor_ui.locale = locale;
    })
}

fn centre(rect: Rect) -> Point2D {
    Point2D::new(
        rect.origin.x + rect.size.x / 2.0,
        rect.origin.y + rect.size.y / 2.0,
    )
}

/// The input rects the hit-test walks, in the panel's own density.
fn input_rects(panel: &PropertyPanel) -> Vec<(PropertyFocus, Rect)> {
    let _density = panel.density_scope();
    let mut rects = sections::editable_input_rects(
        panel.scrolled_rect(PANEL),
        panel.visible_sections(),
        &panel.snapshot.fills,
        &panel.snapshot.effects,
    );
    rects.extend(panel.motion_input_rects(PANEL));
    rects
}

fn action_rects(panel: &PropertyPanel) -> Vec<(PropertyPanelAction, Rect)> {
    let _density = panel.density_scope();
    panel.popup_action_rects(PANEL)
}

/// A painted box as tall as `rect`, on its row, spanning it.
fn painted_as(ops: &[Op], rect: Rect) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    ops.iter().any(|op| match op {
        Op::Fill(r, ..) | Op::Stroke(r, ..) => {
            near(r.origin.y, rect.origin.y)
                && near(r.size.y, rect.size.y)
                && r.origin.x <= rect.origin.x + 0.01
                && r.origin.x + r.size.x >= rect.origin.x + rect.size.x - 0.01
        }
        _ => false,
    })
}

/// A popover covers rows it is not laid out against, so checks that pair a
/// run with the box under it leave these panels out.
fn has_open_menu(name: &str) -> bool {
    name.starts_with("menu: ")
}

/// The Code view paints no inspector rows.
fn has_inputs(name: &str) -> bool {
    name != "code"
}

#[test]
fn an_input_is_hit_where_it_is_painted_in_both_densities() {
    for density in ChromeDensity::ALL {
        for (name, panel) in panels_in(density, Locale::EnUs) {
            if !has_inputs(&name) {
                continue;
            }
            let ops = painted(&panel);
            for (focus, rect) in input_rects(&panel) {
                assert!(
                    painted_as(&ops, rect),
                    "{density:?} {name}: {focus:?} is hit at {rect:?}, where no box is painted"
                );
                // Through the public call, which enters the density itself.
                assert_eq!(
                    panel.hit_test(PANEL, centre(rect)),
                    Some(focus),
                    "{density:?} {name}"
                );
            }
        }
    }
}

/// An action whose hit box is a painted box in Comfortable is one in
/// Compact too, and both densities offer the same actions.
#[test]
fn an_action_box_stays_on_its_painted_box_in_compact() {
    let mut problems = Vec::new();
    let compact = panels_in(ChromeDensity::Compact, Locale::EnUs);
    let comfortable = panels_in(ChromeDensity::Comfortable, Locale::EnUs);
    for ((name, compact), (_, comfortable)) in compact.iter().zip(&comfortable) {
        let (tight, loose) = (action_rects(compact), action_rects(comfortable));
        assert_eq!(tight.len(), loose.len(), "{name}");
        let (tight_ops, loose_ops) = (painted(compact), painted(comfortable));
        for ((action, rect), (_, was)) in tight.iter().zip(&loose) {
            if painted_as(&loose_ops, *was) && !painted_as(&tight_ops, *rect) {
                problems.push(format!(
                    "{name}: {action:?} is hit at {rect:?}, off its painted box"
                ));
            }
            let (now, before) = (
                compact.action_hover_index(PANEL, centre(*rect)),
                comfortable.action_hover_index(PANEL, centre(*was)),
            );
            if now != before && !has_open_menu(name) {
                problems.push(format!("{name}: hover on {action:?}: {now:?}, {before:?}"));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The smallest filled box around `at`, if the text or icon sits in one.
fn container(ops: &[Op], at: Point2D) -> Option<(usize, Rect)> {
    ops.iter()
        .enumerate()
        .filter_map(|(i, op)| match op {
            Op::Fill(r, ..) if r.contains(at) && r.size.y < 60.0 => Some((i, *r)),
            _ => None,
        })
        .min_by(|a, b| (a.1.size.x * a.1.size.y).total_cmp(&(b.1.size.x * b.1.size.y)))
}

/// Text and glyphs keep their offset from the centre of the row they sit
/// in, so no baseline is left behind at the old row height.
#[test]
fn compact_centres_text_and_icons_like_comfortable() {
    let mut problems = Vec::new();
    let compact = panels_in(ChromeDensity::Compact, Locale::EnUs);
    let comfortable = panels_in(ChromeDensity::Comfortable, Locale::EnUs);
    for ((name, compact), (_, comfortable)) in compact.iter().zip(&comfortable) {
        if has_open_menu(name) {
            continue;
        }
        let (tight, loose) = (painted(compact), painted(comfortable));
        assert_eq!(tight.len(), loose.len(), "{name} paints the same things");
        for (now, was) in tight.iter().zip(&loose) {
            let (now_at, was_at, what) = match (now, was) {
                (Op::Text(text, _, a), Op::Text(_, _, b)) => (*a, *b, text),
                (Op::Icon(path, a, size, ..), Op::Icon(_, b, ..)) => (
                    Point2D::new(a.x + size / 2.0, a.y + size / 2.0),
                    Point2D::new(b.x + size / 2.0, b.y + size / 2.0),
                    path,
                ),
                _ => continue,
            };
            let Some((index, was_box)) = container(&loose, was_at) else {
                continue;
            };
            let Op::Fill(now_box, ..) = tight[index] else {
                panic!("{name}: the paint order differs");
            };
            let offset = |at: Point2D, r: Rect| at.y - r.origin.y - r.size.y / 2.0;
            let (tight_offset, loose_offset) = (offset(now_at, now_box), offset(was_at, was_box));
            if (tight_offset - loose_offset).abs() > 0.01 {
                problems.push(format!(
                    "{name}: {what:?} sits {tight_offset} from its row centre, was {loose_offset}"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn compact_applies_the_approved_sizes_and_is_shorter() {
    let compact = panels_in(ChromeDensity::Compact, Locale::EnUs);
    let comfortable = panels_in(ChromeDensity::Comfortable, Locale::EnUs);
    for ((name, compact), (_, comfortable)) in compact.iter().zip(&comfortable) {
        if !has_inputs(name) {
            continue;
        }
        assert!(
            compact.content_height(PANEL) < comfortable.content_height(PANEL),
            "{name}"
        );
    }
    let position_x = |panel: &PropertyPanel| input_rects(panel)[0].1;
    let (tight, loose) = (position_x(&compact[0].1), position_x(&comfortable[0].1));
    assert_eq!((tight.origin.x, tight.size.y), (12.0, 26.0));
    assert_eq!((loose.origin.x, loose.size.y), (16.0, 32.0));
}

/// Whether the run at `at` is a field's label painted over the field.
fn stands_above_a_field(ops: &[Op], at: Point2D) -> bool {
    ops.iter().any(|op| match op {
        Op::Fill(r, ..) => {
            (r.origin.x - at.x).abs() < 0.01 && (0.0..12.0).contains(&(r.origin.y - at.y))
        }
        _ => false,
    })
}

/// Compact cuts no label that Comfortable shows whole, and a run that
/// stayed inside its box still does, in every locale.
#[test]
fn compact_fits_every_label_comfortable_fits_in_every_locale() {
    let mut problems = Vec::new();
    for locale in Locale::ALL {
        let compact = panels_in(ChromeDensity::Compact, locale);
        let comfortable = panels_in(ChromeDensity::Comfortable, locale);
        for ((name, compact), (_, comfortable)) in compact.iter().zip(&comfortable) {
            let (tight, loose) = (painted(compact), painted(comfortable));
            for (now, was) in tight.iter().zip(&loose) {
                let (Op::Text(now_text, _, now_at), Op::Text(was_text, _, was_at)) = (now, was)
                else {
                    continue;
                };
                let cut = now_text.ends_with('…') && !was_text.ends_with('…');
                // Above its field a label has the whole width; beside the
                // value a host test checks it on real font metrics.
                if cut && !stands_above_a_field(&loose, *was_at) {
                    problems.push(format!(
                        "{locale:?} {name}: {was_text:?} became {now_text:?}"
                    ));
                }
                if has_open_menu(name) {
                    continue;
                }
                let Some((index, was_box)) = container(&loose, *was_at) else {
                    continue;
                };
                let Op::Fill(now_box, ..) = tight[index] else {
                    panic!("{name}: the paint order differs");
                };
                // Measured one size up from the smallest label, so this
                // errs on the wide side in both densities alike.
                let overhang = |text: &str, at: Point2D, r: Rect| {
                    at.x + chrome_width(text) - r.origin.x - r.size.x
                };
                if overhang(was_text, *was_at, was_box) <= 0.0 {
                    let over = overhang(now_text, *now_at, now_box);
                    // The caller's font metrics round to a tenth.
                    if over > 0.5 {
                        problems.push(format!("{locale:?} {name}: {now_text:?} runs {over} out"));
                    }
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Building a panel changes nothing around it: geometry helpers called
/// outside a panel see the default density.
#[test]
fn a_compact_panel_leaves_no_density_behind() {
    for (_, panel) in panels_in(ChromeDensity::Compact, Locale::EnUs) {
        painted(&panel);
        panel.hit_test_action(PANEL, Point2D::new(40.0, 80.0));
    }
    assert_eq!(
        crate::widgets::chrome_density::metrics(),
        ChromeDensity::default().metrics()
    );
}

/// The tests below press through the public calls at points taken from rects
/// laid out under a scope of their own. A method that forgets to enter the
/// panel's density then answers for the Comfortable layout and misses.
#[test]
fn a_press_on_an_action_box_runs_that_action_in_both_densities() {
    let compact = panels_in(ChromeDensity::Compact, Locale::EnUs);
    let comfortable = panels_in(ChromeDensity::Comfortable, Locale::EnUs);
    let mut problems = Vec::new();
    let mut pressed = 0;
    for ((name, compact), (_, comfortable)) in compact.iter().zip(&comfortable) {
        if has_open_menu(name) || !has_inputs(name) {
            continue;
        }
        for ((_, rect), (_, was)) in action_rects(compact).iter().zip(action_rects(comfortable)) {
            let hit = |panel: &PropertyPanel, rect: Rect| {
                panel
                    .hit_test_action(PANEL, centre(rect))
                    .map(|action| std::mem::discriminant(&action))
            };
            let (now, before) = (hit(compact, *rect), hit(comfortable, was));
            pressed += usize::from(before.is_some());
            if now != before {
                problems.push(format!("{name}: a press at {rect:?}"));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(pressed > 100, "{pressed} actions pressed");
}

#[test]
fn the_font_picker_is_hit_where_compact_lays_it_out() {
    use super::property_panel_typography::{font_picker_layout, FontPickerRow};
    let mut state = state();
    state.editor_ui.chrome_density = ChromeDensity::Compact;
    let families = ["Avenir", "Georgia", "Menlo"].map(str::to_owned);
    state.editor_ui.system_font_families = families.to_vec().into();
    state.set_single_selection(NodeId::new("text"));
    let mut panel = PropertyPanel::for_selection(&state).expect("panel builds");
    panel.font_picker.open = true;
    let entries = panel.font_picker_entries();
    let layout = {
        let _density = panel.density_scope();
        font_picker_layout(
            panel.scrolled_rect(PANEL),
            panel.visible_sections(),
            &entries,
            false,
            0.0,
        )
        .expect("the text section is on show")
    };
    let mut rows = 0;
    for (row, rect) in &layout.rows {
        let FontPickerRow::Entry(index) = row else {
            continue;
        };
        // Just inside the row's top edge: half a row of drift is a miss.
        let at = Point2D::new(rect.origin.x + 12.0, rect.origin.y + 1.0);
        if !layout.viewport.contains(at) {
            continue;
        }
        rows += 1;
        assert_eq!(
            panel.hit_test_action(PANEL, at),
            Some(PropertyPanelAction::SetFontFamilyIndex(*index))
        );
        assert_eq!(panel.font_picker_entry_index_at(PANEL, at), Some(*index));
        assert!(panel.font_picker_contains(PANEL, at));
    }
    assert!(rows >= 3, "{rows} rows on show");
}

#[test]
fn the_effect_add_menu_is_hit_where_compact_lays_it_out() {
    use super::property_panel::EffectAddMenuHit;
    use super::property_panel_effects::{effect_add_menu_rect, effect_add_menu_row_rects};
    let mut state = state();
    state.editor_ui.chrome_density = ChromeDensity::Compact;
    state.set_single_selection(NodeId::new("frame"));
    let mut panel = PropertyPanel::for_selection(&state).expect("panel builds");
    panel.effect_add_picker_open = true;
    let menu = {
        let _density = panel.density_scope();
        let button = panel
            .effect_add_button_rect(panel.scrolled_rect(PANEL))
            .expect("the effects section is on show");
        effect_add_menu_rect(button)
    };
    assert_eq!(panel.effect_add_menu_rect(PANEL), Some(menu));
    for (index, (action, row)) in effect_add_menu_row_rects(menu).into_iter().enumerate() {
        let at = Point2D::new(row.origin.x + 12.0, row.origin.y + 1.0);
        assert_eq!(
            panel.hit_test_action(PANEL, at),
            Some(action.clone()),
            "row {index}"
        );
        assert_eq!(
            panel.effect_add_menu_hit(PANEL, at),
            EffectAddMenuHit::Row(action)
        );
        assert_eq!(panel.effect_add_menu_row_at(PANEL, at), Some(index));
        assert!(panel.effect_add_menu_contains(PANEL, at));
    }
}

/// Near the panel's end the menu opens upward: every row stays inside the
/// panel and can be pressed (#402).
#[test]
fn the_effect_add_menu_stays_whole_near_the_panels_end() {
    for density in ChromeDensity::ALL {
        let mut state = state();
        state.editor_ui.chrome_density = density;
        state.set_single_selection(NodeId::new("frame"));
        let mut panel = PropertyPanel::for_selection(&state).expect("panel builds");
        panel.effect_add_picker_open = true;
        let button = {
            let _density = panel.density_scope();
            panel
                .effect_add_button_rect(panel.scrolled_rect(PANEL))
                .expect("the effects section is on show")
        };
        // A slot that ends just under the "+".
        let bottom = button.origin.y + button.size.y + 20.0;
        let slot = Rect::xywh(
            PANEL.origin.x,
            PANEL.origin.y,
            PANEL.size.x,
            bottom - PANEL.origin.y,
        );
        let menu = panel.effect_add_menu_rect(slot).expect("open");
        assert!(menu.origin.y + menu.size.y <= bottom, "{density:?}");
        assert!(menu.origin.y >= slot.origin.y);
        let rows = super::property_panel_effects::effect_add_menu_row_rects(menu);
        for (action, row) in rows {
            let at = Point2D::new(row.origin.x + 12.0, row.origin.y + row.size.y / 2.0);
            assert_eq!(panel.hit_test_action(slot, at), Some(action));
        }
    }
}

#[test]
fn the_code_view_strip_is_hit_where_compact_lays_it_out() {
    use super::property_panel_action::CodegenAction;
    use super::property_panel_code::code_action_rects_in_panel_with_locale_for_touch;
    let (_, panel) = panels_in(ChromeDensity::Compact, Locale::EnUs)
        .into_iter()
        .find(|(name, _)| name == "code")
        .expect("the Code view is in the list");
    let rects = {
        let _density = panel.density_scope();
        code_action_rects_in_panel_with_locale_for_touch(PANEL, &panel.codegen, panel.locale)
    };
    let mut chips = 0;
    for (action, rect) in &rects {
        let at = Point2D::new(centre(*rect).x, rect.origin.y + 1.0);
        // A scroll chevron covers the chip under it, so take what is on top.
        let (top, _) = rects
            .iter()
            .find(|(_, rect)| rect.contains(at))
            .expect("the point is in its own rect");
        assert_eq!(
            panel.hit_test_action(PANEL, at),
            Some(PropertyPanelAction::Codegen(*top)),
            "{action:?}"
        );
        if let CodegenAction::SelectFramework(framework) = top {
            chips += 1;
            assert_eq!(panel.code_hover_at(PANEL, at).0, Some(*framework));
        }
    }
    assert!(chips >= 2, "{chips} framework chips on show");
}
