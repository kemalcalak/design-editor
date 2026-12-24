//! Trials made from a kept spare document (`de_editor_core::spare_copy`)
//! must answer, and write, exactly what trials on fresh copies do.

use std::collections::BTreeMap;
use std::sync::Arc;

use de_editor_core::shared_state::SharedState;
use de_editor_core::spare_copy::SpareCopy;
use de_editor_core::{EditorCommand, EditorState, PenNodeExt};
use jian_ops_schema::node::PenNode;
use serde_json::json;

use super::batch_design_result::batch_design_shared;
use super::root_placement::place_new_roots;
use super::script_execute::{
    execute_shared_with_renderer, ExportRequest, ExportWritten, ScriptRenderError, ScriptRenderer,
};
use super::{ImageContent, McpTool, ToolOutcome};

struct NoRenderer;

impl ScriptRenderer for NoRenderer {
    fn screenshot(
        &self,
        _: &EditorState,
        _: Option<&str>,
    ) -> Result<ImageContent, ScriptRenderError> {
        unreachable!("no script here renders")
    }

    fn export(
        &self,
        _: &EditorState,
        _: &ExportRequest,
    ) -> Result<ExportWritten, ScriptRenderError> {
        unreachable!("no script here exports")
    }
}

/// Two pages of boards with overlapping labels, a master and an instance.
fn editor() -> EditorState {
    let label = |id: String, y: usize| json!({"type": "text", "id": id, "content": "Some words", "fontSize": 40, "x": 10, "y": y, "width": 300, "height": 50});
    let board = |id: &str, x: usize| {
        json!({"type": "frame", "id": id, "x": x, "y": 0, "width": 400, "height": 400, "children": [
            label(format!("{id}-a"), 0), label(format!("{id}-b"), 90)]})
    };
    let mut master = board("master", 900);
    master["reusable"] = json!(true);
    let instance = json!({"type": "ref", "id": "inst", "ref": "master", "x": 1400, "y": 0});
    let doc = json!({"version": "1.0", "children": [], "pages": [
        {"id": "p1", "name": "One", "children": [board("a", 0), board("b", 450), master, instance]},
        {"id": "p2", "name": "Two", "children": [board("c", 0), board("d", 450)]}]});
    EditorState::from_document(serde_json::from_value(doc).expect("document"))
}

/// Every id, and (three times as often) every frame, which may be a parent.
fn collect_ids(nodes: &[PenNode], out: &mut Vec<String>) {
    for node in nodes {
        let copies = if matches!(node, PenNode::Frame(_)) {
            3
        } else {
            1
        };
        out.extend((0..copies).map(|_| node.id_str().to_string()));
        collect_ids(node.children().map_or(&[], Vec::as_slice), out);
    }
}

struct Random(u64);

impl Random {
    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % count as u64) as usize
    }

    fn pick<'a>(&mut self, from: &'a [String]) -> &'a str {
        &from[self.below(from.len())]
    }
}

fn line(random: &mut Random, ids: &[String], n: usize) -> String {
    let target = random.pick(ids);
    let parent = match random.below(3) {
        0 => "null".to_string(),
        1 if n > 0 => format!("v{}", n - 1),
        _ => format!("\"{target}\""),
    };
    let y = random.below(300);
    match random.below(10) {
        0 => format!("U(\"{target}\", {{\"y\":{y}}})"),
        1 => format!("D(\"{target}\")"),
        2 => format!("M(\"{target}\", {parent})"),
        3 => format!("v{n}=C(\"{target}\", {parent}, {{\"name\":\"Copy {n}\"}})"),
        4 => format!("v{n}=R(\"{target}\", {{\"type\":\"rectangle\",\"width\":30,\"height\":{y}}})"),
        5 => format!("v{n}=I({parent}, {{\"type\":\"ref\",\"ref\":\"master\",\"y\":{y}}})"),
        6 => format!("v{n}=I({parent}, {{\"type\":\"text\",\"content\":\"Added words\",\"fontSize\":40,\"width\":300,\"height\":50,\"x\":10,\"y\":{y}}})"),
        _ => format!("v{n}=I({parent}, {{\"type\":\"frame\",\"name\":\"Card {n}\",\"width\":300,\"height\":200,\"children\":[{{\"type\":\"text\",\"content\":\"Card {n}\"}}]}})"),
    }
}

fn script(random: &mut Random, ids: &[String]) -> String {
    let target = random.pick(ids);
    let count = 1 + random.below(4);
    match random.below(3) {
        0 => format!("for (let i = 0; i < {count}; i++) {{ Insert(null, {{type: \"frame\", name: \"S\" + i, width: 200, height: 100}}); }}"),
        1 => format!("for (let i = 0; i < {count}; i++) {{ Insert(\"{target}\", {{type: \"text\", content: \"S\" + i}}); }}"),
        _ => format!("Update(\"{target}\", {{name: \"Scripted {count}\"}});"),
    }
}

/// One call as the host makes it: the tool, then root placement.
fn run(
    state: &SharedState,
    tool: &str,
    args: &BTreeMap<String, String>,
) -> (String, Option<EditorCommand>) {
    let outcome = if tool == "execute" {
        execute_shared_with_renderer(state.clone(), Arc::new(NoRenderer)).call(args)
    } else {
        batch_design_shared(state.clone())
            .with_overlap_warnings()
            .call(args)
    };
    let text = format!("{outcome:?}");
    let command = match outcome {
        ToolOutcome::OkWithCommand(_, cmd) | ToolOutcome::OkJsonWithCommand(_, cmd) => Some(cmd),
        ToolOutcome::OkJsonWithImages { command, .. } => command,
        _ => None,
    };
    let command = command.map(|cmd| place_new_roots(state, tool, args, &cmd).unwrap_or(cmd));
    (text, command)
}

#[test]
fn random_writes_on_a_spare_equal_writes_on_fresh_copies() {
    let (mut written, mut refused, mut placed) = (0, 0, 0);
    for seed in 1..=6u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut live = editor();
        let spare = SpareCopy::default();
        for step in 0..40 {
            let mut ids = Vec::new();
            collect_ids(live.active_children(), &mut ids);
            if random.below(6) == 0 {
                ids.push("missing".into());
            }
            let (tool, key, input) = if random.below(4) == 0 {
                ("execute", "script", script(&mut random, &ids))
            } else {
                let lines = [1, 1, 2, 5][random.below(4)];
                let program: Vec<String> = (0..lines).map(|n| line(&mut random, &ids, n)).collect();
                ("batch_design", "operations", program.join("\n"))
            };
            let args = BTreeMap::from([(key.to_string(), input.clone())]);
            let on_spare = SharedState::with_spare(live.clone(), spare.clone());
            let before = live.doc.clone();
            let got = run(&on_spare, tool, &args);
            let expected = run(&SharedState::copied(&live), tool, &args);
            assert_eq!(got, expected, "seed {seed} step {step}: {input}");
            assert_eq!(on_spare.doc, before, "seed {seed} step {step}: {input}");
            match got.1 {
                Some(cmd) => {
                    let roots = live.active_children().len();
                    if live.apply(cmd) {
                        written += 1;
                        placed += usize::from(live.active_children().len() > roots);
                    }
                }
                None => refused += 1,
            }
            match random.below(8) {
                0 => drop(live.undo()),
                1 => {
                    live.ui.active_page_index = random.below(2);
                }
                _ => {}
            }
        }
    }
    assert!(
        written > 60 && refused > 20 && placed > 15,
        "writes {written}, refusals {refused}, new roots {placed}"
    );
}
