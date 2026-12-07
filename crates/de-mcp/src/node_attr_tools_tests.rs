//! Tests for `mcp::node_attr_tools`.
//!
//! Ported off the old shell-core `Document` onto `de_editor_core::
//! EditorState`. These cover the tool layer — argument validation +
//! `EditorCommand` emission — plus a handful of end-to-end checks
//! through `EditorState::apply`. The apply-path semantics themselves
//! are exhaustively covered by `de-editor-core`'s `command_tests.rs`.

use super::node_attr_tools::*;
use super::test_fixtures::{rect, state_with, text};
use super::{EditorCommand, McpTool, ToolErrorCode, ToolOutcome};
use de_editor_core::{EditorState, NodeId};
use std::collections::BTreeMap;

const TEXT_ID: &str = "n101";
const RECT_ID: &str = "n202";
const LINE_ID: &str = "n303";

fn state_with_text_node() -> EditorState {
    state_with(vec![text(TEXT_ID, "label", 0.0, 0.0, 100.0, 24.0, "Hello")])
}

fn state_with_rect_node() -> EditorState {
    state_with(vec![rect(RECT_ID, "box", 0.0, 0.0, 50.0, 50.0)])
}

#[test]
fn set_node_font_size_rejects_non_positive() {
    let tool = set_node_font_size_snapshot();
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), TEXT_ID.into());
    args.insert("font_size".into(), "-1".into());
    match tool.call(&args) {
        ToolOutcome::Err(code, _) => assert_eq!(code, ToolErrorCode::InvalidArgument),
        other => panic!("expected InvalidArgument, got {other:?}"),
    }
}

#[test]
fn set_node_font_size_returns_command() {
    let tool = set_node_font_size_snapshot();
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), TEXT_ID.into());
    args.insert("font_size".into(), "32".into());
    match tool.call(&args) {
        ToolOutcome::OkWithCommand(_, EditorCommand::SetNodeFontSize { node_id, font_size }) => {
            assert_eq!(node_id.as_str(), TEXT_ID);
            assert_eq!(font_size, 32.0);
        }
        other => panic!("expected SetNodeFontSize, got {other:?}"),
    }
}

#[test]
fn set_node_font_size_command_applies_on_text_kind() {
    let mut s = state_with_text_node();
    assert!(s.apply(EditorCommand::SetNodeFontSize {
        node_id: NodeId::new(TEXT_ID),
        font_size: 32.0,
    }));
    // Non-text kind rejects.
    let mut r = state_with_rect_node();
    assert!(!r.apply(EditorCommand::SetNodeFontSize {
        node_id: NodeId::new(RECT_ID),
        font_size: 24.0,
    }));
}

#[test]
fn set_node_font_weight_tool_rejects_out_of_range() {
    let tool = set_node_font_weight_snapshot();
    for bad in ["0", "1001", "5000"] {
        let mut args = BTreeMap::new();
        args.insert("node_id".into(), TEXT_ID.into());
        args.insert("font_weight".into(), bad.into());
        match tool.call(&args) {
            ToolOutcome::Err(code, _) => {
                assert_eq!(code, ToolErrorCode::InvalidArgument, "weight {bad}")
            }
            other => panic!("expected InvalidArgument for {bad}, got {other:?}"),
        }
    }
}

#[test]
fn set_node_font_weight_command_applies_on_text_kind() {
    let mut s = state_with_text_node();
    assert!(s.apply(EditorCommand::SetNodeFontWeight {
        node_id: NodeId::new(TEXT_ID),
        font_weight: 700,
    }));
    let mut r = state_with_rect_node();
    assert!(!r.apply(EditorCommand::SetNodeFontWeight {
        node_id: NodeId::new(RECT_ID),
        font_weight: 700,
    }));
}

#[test]
fn set_node_stroke_hex_command_applies() {
    let mut s = state_with_rect_node();
    assert!(s.apply(EditorCommand::SetNodeStrokeHex {
        node_id: NodeId::new(RECT_ID),
        hex: "#00ff00".into(),
    }));
}

#[test]
fn set_node_stroke_width_command_applies() {
    let mut s = state_with_rect_node();
    assert!(s.apply(EditorCommand::SetNodeStrokeWidth {
        node_id: NodeId::new(RECT_ID),
        width: 4.0,
    }));
}

#[test]
fn set_node_stroke_width_tool_rejects_negative() {
    let tool = set_node_stroke_width_snapshot();
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), RECT_ID.into());
    args.insert("width".into(), "-1".into());
    match tool.call(&args) {
        ToolOutcome::Err(code, _) => assert_eq!(code, ToolErrorCode::InvalidArgument),
        other => panic!("expected InvalidArgument, got {other:?}"),
    }
}

#[test]
fn set_node_stroke_side_width_returns_command() {
    let tool = set_node_stroke_side_width_snapshot();
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), RECT_ID.into());
    args.insert("side".into(), "bottom".into());
    args.insert("width".into(), "3".into());
    match tool.call(&args) {
        ToolOutcome::OkWithCommand(
            _,
            EditorCommand::SetNodeStrokeSideWidth {
                node_id,
                side,
                width,
            },
        ) => {
            assert_eq!(node_id.as_str(), RECT_ID);
            assert_eq!(side, de_editor_core::StrokeSide::Bottom);
            assert_eq!(width, 3.0);
        }
        other => panic!("expected SetNodeStrokeSideWidth, got {other:?}"),
    }
}

#[test]
fn set_node_stroke_side_width_rejects_unknown_side() {
    let tool = set_node_stroke_side_width_snapshot();
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), RECT_ID.into());
    args.insert("side".into(), "diagonal".into());
    args.insert("width".into(), "2".into());
    match tool.call(&args) {
        ToolOutcome::Err(code, _) => assert_eq!(code, ToolErrorCode::InvalidArgument),
        other => panic!("expected InvalidArgument, got {other:?}"),
    }
}

#[test]
fn set_node_stroke_side_width_rejects_negative() {
    let tool = set_node_stroke_side_width_snapshot();
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), RECT_ID.into());
    args.insert("side".into(), "top".into());
    args.insert("width".into(), "-1".into());
    match tool.call(&args) {
        ToolOutcome::Err(code, _) => assert_eq!(code, ToolErrorCode::InvalidArgument),
        other => panic!("expected InvalidArgument, got {other:?}"),
    }
}

#[test]
fn set_node_fill_hex_command_applies() {
    let mut s = state_with_rect_node();
    assert!(s.apply(EditorCommand::SetNodeFillHex {
        node_id: NodeId::new(RECT_ID),
        hex: "#0080ff".into(),
    }));
}

#[test]
fn set_node_name_returns_command() {
    let tool = set_node_name_snapshot();
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), RECT_ID.into());
    args.insert("name".into(), "new name".into());
    match tool.call(&args) {
        ToolOutcome::OkWithCommand(_, EditorCommand::SetNodeName { node_id, name }) => {
            assert_eq!(node_id.as_str(), RECT_ID);
            assert_eq!(name, "new name");
        }
        other => panic!("expected SetNodeName, got {other:?}"),
    }
}

#[test]
fn set_node_name_tool_rejects_empty_at_call_time() {
    let tool = set_node_name_snapshot();
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), RECT_ID.into());
    args.insert("name".into(), "   ".into());
    match tool.call(&args) {
        ToolOutcome::Err(code, _) => assert_eq!(code, ToolErrorCode::InvalidArgument),
        other => panic!("expected InvalidArgument, got {other:?}"),
    }
}

#[test]
fn node_attr_tools_reject_empty_node_id() {
    // The canonical schema uses string ids; the empty string (NONE
    // sentinel) is rejected at the wire layer.
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), "".into());
    args.insert("hex".into(), "#ffffff".into());
    match set_node_fill_hex_snapshot().call(&args) {
        ToolOutcome::Err(code, _) => assert_eq!(code, ToolErrorCode::InvalidArgument),
        other => panic!("expected InvalidArgument, got {other:?}"),
    }
}

#[test]
fn unknown_node_id_rejects_at_apply_time() {
    let mut s = state_with_rect_node();
    let unknown = NodeId::new("n9999");
    assert!(!s.apply(EditorCommand::SetNodeFillHex {
        node_id: unknown.clone(),
        hex: "#ffffff".into(),
    }));
    assert!(!s.apply(EditorCommand::SetNodeName {
        node_id: unknown.clone(),
        name: "x".into(),
    }));
    assert!(!s.apply(EditorCommand::SetNodeStrokeWidth {
        node_id: unknown,
        width: 2.0,
    }));
}

fn stroke_style_args(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut args = BTreeMap::new();
    args.insert("node_id".into(), RECT_ID.into());
    for (key, value) in pairs {
        args.insert((*key).into(), (*value).into());
    }
    args
}

fn rect_stroke_style(s: &EditorState) -> de_editor_core::fills::StrokeStyleFields {
    stroke_style_of(s, RECT_ID)
}

fn stroke_style_of(s: &EditorState, id: &str) -> de_editor_core::fills::StrokeStyleFields {
    let node =
        de_editor_core::walkers::find_node(s.active_children(), &NodeId::new(id)).expect("node");
    de_editor_core::fills::node_stroke_style(node).expect("stroke")
}

/// #89: `set_node_stroke_style` writes cap / join / dash onto an
/// existing stroke, leaves omitted fields alone, and clears the dash.
#[test]
fn set_node_stroke_style_writes_and_clears() {
    use jian_ops_schema::style::{StrokeCap, StrokeJoin};
    let tool = set_node_stroke_style_snapshot();
    let mut s = state_with_rect_node();
    assert!(s.apply(EditorCommand::SetNodeStrokeWidth {
        node_id: NodeId::new(RECT_ID),
        width: 2.0,
    }));
    let apply = |s: &mut EditorState, args: &BTreeMap<String, String>| match tool.call(args) {
        ToolOutcome::OkWithCommand(_, command) => assert!(s.apply(command)),
        other => panic!("expected a command, got {other:?}"),
    };
    apply(
        &mut s,
        &stroke_style_args(&[
            ("cap", "butt"),
            ("join", "bevel"),
            ("dash_pattern", "[4, 2]"),
        ]),
    );
    apply(&mut s, &stroke_style_args(&[("dash_offset", "1")]));
    let style = rect_stroke_style(&s);
    assert_eq!(style.cap, Some(StrokeCap::None));
    assert_eq!(style.join, Some(StrokeJoin::Bevel));
    assert_eq!(style.dash_pattern, Some(vec![4.0, 2.0]));
    assert_eq!(style.dash_offset, Some(1.0));

    apply(&mut s, &stroke_style_args(&[("dash_pattern", "none")]));
    let style = rect_stroke_style(&s);
    assert_eq!(style.dash_pattern, None);
    assert_eq!(style.join, Some(StrokeJoin::Bevel), "untouched field kept");
}

#[test]
fn set_node_stroke_style_rejects_bad_input_and_strokeless_nodes() {
    let tool = set_node_stroke_style_snapshot();
    match tool.call(&stroke_style_args(&[])) {
        ToolOutcome::Err(code, _) => assert_eq!(code, ToolErrorCode::MissingArgument),
        other => panic!("expected MissingArgument, got {other:?}"),
    }
    for pairs in [
        &[("cap", "pointy")][..],
        &[("join", "sharp")][..],
        &[("dash_pattern", "4 x")][..],
        &[("dash_pattern", "-1 2")][..],
        &[("dash_pattern", "0 0")][..],
        &[("dash_offset", "inf")][..],
    ] {
        match tool.call(&stroke_style_args(pairs)) {
            ToolOutcome::Err(code, _) => assert_eq!(code, ToolErrorCode::InvalidArgument),
            other => panic!("{pairs:?}: expected InvalidArgument, got {other:?}"),
        }
    }
    let mut s = state_with_rect_node();
    assert!(!s.apply(EditorCommand::SetNodeStrokeStyle {
        node_id: NodeId::new(RECT_ID),
        style: de_editor_core::fills::StrokeStyleWrite {
            cap: Some(jian_ops_schema::style::StrokeCap::Round),
            ..Default::default()
        },
    }));
}

/// #142: `inner_shadow` lands the Effects add menu's inset shadow; an
/// unknown kind still names every accepted one.
#[test]
fn add_node_effect_accepts_inner_shadow() {
    let tool = add_node_effect_snapshot();
    let args = |kind: &str| {
        BTreeMap::from([
            ("node_id".to_string(), RECT_ID.to_string()),
            ("kind".to_string(), kind.to_string()),
        ])
    };
    let mut s = state_with_rect_node();
    match tool.call(&args("inner_shadow")) {
        ToolOutcome::OkWithCommand(_, command) => assert!(s.apply(command)),
        other => panic!("expected a command, got {other:?}"),
    }
    let node = de_editor_core::walkers::find_node(s.active_children(), &NodeId::new(RECT_ID))
        .expect("rect");
    assert_eq!(
        de_editor_core::fills::node_effects(node),
        [jian_ops_schema::style::PenEffect::Shadow(
            de_editor_core::fills::panel_shadow_body(Some(true))
        )]
    );

    match tool.call(&args("glow")) {
        ToolOutcome::Err(code, message) => {
            assert_eq!(code, ToolErrorCode::InvalidArgument);
            assert!(message.contains("inner_shadow"), "{message}");
        }
        other => panic!("expected InvalidArgument, got {other:?}"),
    }
}

/// #389: `set_node_stroke_style` takes `width_profile` as a preset name or
/// as width points (parsed from the JSON-RPC line like a client sends
/// them), applies it as one command, and a
/// uniform write removes it again.
#[test]
fn set_node_stroke_style_width_profile_round_trips_through_the_parser() {
    use jian_ops_schema::style::StrokeWidthPreset;
    let tool = set_node_stroke_style_snapshot();
    // A profile shows on lines and paths only, so the round trip runs on a line.
    let line: jian_ops_schema::node::PenNode = serde_json::from_str(&format!(
        r#"{{"type":"line","id":"{LINE_ID}","x":0,"y":0,"x2":100,"y2":0,"stroke":{{"thickness":2}}}}"#
    ))
    .expect("line");
    let mut s = state_with(vec![line]);
    let call = |arguments: &str| {
        let line = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"set_node_stroke_style","arguments":{arguments}}}}}"#
        );
        super::parse_tool_call(&line).expect("the array argument parses")
    };
    let apply = |s: &mut EditorState, arguments: &str| match tool.call(&call(arguments).arguments) {
        ToolOutcome::OkWithCommand(_, command) => assert!(s.apply(command)),
        other => panic!("{arguments}: expected a command, got {other:?}"),
    };

    apply(
        &mut s,
        &format!(r#"{{"node_id":"{LINE_ID}","width_profile":"taper_both"}}"#),
    );
    let profile = stroke_style_of(&s, LINE_ID)
        .width_profile
        .expect("preset written");
    assert_eq!(profile.preset, StrokeWidthPreset::TaperBoth);
    assert_eq!(profile.points, None);

    apply(
        &mut s,
        &format!(
            r#"{{"node_id":"{LINE_ID}","width_profile":[{{"t":1,"width":0.5}},{{"t":0,"width":2}}]}}"#
        ),
    );
    let profile = stroke_style_of(&s, LINE_ID)
        .width_profile
        .expect("points written");
    assert_eq!(profile.preset, StrokeWidthPreset::Custom);
    let points = profile.points.expect("points");
    assert_eq!(points.len(), 2);
    assert_eq!((points[0].t, points[0].width), (0.0, 2.0), "sorted by t");
    assert_eq!((points[1].t, points[1].width), (1.0, 0.5));

    apply(
        &mut s,
        &format!(r#"{{"node_id":"{LINE_ID}","width_profile":[[0,0.25],[1,1]]}}"#),
    );
    assert_eq!(
        stroke_style_of(&s, LINE_ID)
            .width_profile
            .unwrap()
            .points
            .unwrap()[0]
            .width,
        0.25,
        "the pair spelling works"
    );

    apply(
        &mut s,
        &format!(r#"{{"node_id":"{LINE_ID}","width_profile":"uniform"}}"#),
    );
    assert_eq!(stroke_style_of(&s, LINE_ID).width_profile, None);
}

#[test]
fn set_node_stroke_style_refuses_bad_width_profiles() {
    let tool = set_node_stroke_style_snapshot();
    for value in [
        "\"zigzag\"",
        "[]",
        "[[0, 1]",
        "[{\"t\":2,\"width\":1}]",
        "[{\"t\":0,\"width\":-1}]",
        "[[0, 1, 2]]",
        "{\"points\":3}",
    ] {
        let mut args = stroke_style_args(&[]);
        args.insert("width_profile".into(), value.trim_matches('"').into());
        if value.starts_with('"') {
            args.insert("width_profile".into(), "zigzag".into());
        }
        match tool.call(&args) {
            ToolOutcome::Err(code, _) => {
                assert_eq!(code, ToolErrorCode::InvalidArgument, "{value}")
            }
            other => panic!("{value}: expected InvalidArgument, got {other:?}"),
        }
    }
}

/// #389: a width profile on a node that cannot show it, or together with a
/// dash, is refused with the reason before anything is written.
#[test]
fn set_node_stroke_style_refuses_a_profile_a_node_cannot_show_or_with_a_dash() {
    let line: jian_ops_schema::node::PenNode = serde_json::from_str(
        r#"{"type":"line","id":"ln","x":0,"y":0,"x2":100,"y2":0,"stroke":{"thickness":4,"dashPattern":[4,2]}}"#,
    )
    .expect("line");
    let profiled: jian_ops_schema::node::PenNode = serde_json::from_str(
        r#"{"type":"line","id":"pl","x":0,"y":0,"x2":100,"y2":0,"stroke":{"thickness":4,"widthProfile":{"preset":"taper_end"}}}"#,
    )
    .expect("line");
    let mut s = state_with(vec![
        rect(RECT_ID, "box", 0.0, 0.0, 50.0, 50.0),
        line,
        profiled,
    ]);
    assert!(s.apply(EditorCommand::SetNodeStrokeWidth {
        node_id: NodeId::new(RECT_ID),
        width: 2.0,
    }));
    let tool = set_node_stroke_style_for(&s);
    let call = |id: &str, pairs: &[(&str, &str)]| {
        let mut args = BTreeMap::new();
        args.insert("node_id".to_owned(), id.to_owned());
        for (k, v) in pairs {
            args.insert((*k).to_owned(), (*v).to_owned());
        }
        tool.call(&args)
    };
    let refused = |outcome: ToolOutcome| match outcome {
        ToolOutcome::Err(code, message) => {
            assert_eq!(code, ToolErrorCode::InvalidArgument);
            message
        }
        other => panic!("expected a refusal, got {other:?}"),
    };
    let message = refused(call("gone", &[("cap", "round")]));
    assert!(message.contains("not on the active page"), "{message}");
    let message = refused(call(RECT_ID, &[("width_profile", "taper_end")]));
    assert!(
        message.contains("lines and paths") && message.contains("rectangle"),
        "{message}"
    );
    let message = refused(call("ln", &[("width_profile", "taper_both")]));
    assert!(message.contains("dash"), "{message}");
    let message = refused(call("pl", &[("dash_pattern", "4 2")]));
    assert!(message.contains("dash"), "{message}");
    // Clearing the dash in the same call, or no dash at all, is fine; so is
    // making a box uniform, and unrelated writes next to a profile.
    for (id, pairs) in [
        (
            "ln",
            vec![("width_profile", "taper_both"), ("dash_pattern", "none")],
        ),
        ("pl", vec![("cap", "round")]),
        (RECT_ID, vec![("width_profile", "uniform")]),
        ("pl", vec![("dash_pattern", "none")]),
    ] {
        assert!(
            matches!(call(id, &pairs), ToolOutcome::OkWithCommand(..)),
            "{id}: {pairs:?}"
        );
    }
}
