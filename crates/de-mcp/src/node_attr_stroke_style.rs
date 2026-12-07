//! Argument parsing for `set_node_stroke_style` (#89, #389), split out of
//! `node_attr_tools.rs` at the 800-line cap.

use std::collections::BTreeMap;

use de_editor_core::fills::MAX_MITER_LIMIT;
use jian_ops_schema::style::StrokeEndCap;

use crate::{ToolErrorCode, ToolOutcome};

/// The names `stroke_start` / `stroke_end` take, in the schema's order.
pub(crate) const END_NAMES: [(&str, StrokeEndCap); 8] = [
    ("none", StrokeEndCap::None),
    ("round", StrokeEndCap::Round),
    ("square", StrokeEndCap::Square),
    ("line_arrow", StrokeEndCap::LineArrow),
    ("triangle_arrow", StrokeEndCap::TriangleArrow),
    ("reversed_triangle", StrokeEndCap::ReversedTriangle),
    ("circle", StrokeEndCap::Circle),
    ("diamond", StrokeEndCap::Diamond),
];

/// What `stroke_start` / `stroke_end` writes: `None` leaves the end
/// alone, `Some(None)` unsets it (`null`, `"auto"`, `"unset"`, `"cap"` or
/// `""`: the end falls back to the stroke's `cap` again), `Some(Some(_))`
/// sets it.
#[allow(clippy::result_large_err)]
fn parse_end(
    args: &BTreeMap<String, String>,
    key: &str,
) -> Result<Option<Option<StrokeEndCap>>, ToolOutcome> {
    let Some(raw) = args.get(key) else {
        return Ok(None);
    };
    let wanted = raw.trim().to_ascii_lowercase().replace('-', "_");
    if matches!(wanted.as_str(), "" | "null" | "auto" | "unset" | "cap") {
        return Ok(Some(None));
    }
    let wanted = if wanted == "butt" {
        "none".to_owned()
    } else {
        wanted
    };
    END_NAMES
        .iter()
        .find(|(name, _)| *name == wanted)
        .map(|(_, cap)| Some(Some(*cap)))
        .ok_or_else(|| {
            let names: Vec<&str> = END_NAMES.iter().map(|(name, _)| *name).collect();
            invalid(format!(
                "{key} must be one of {}, or null / auto to fall back to cap, got {raw:?}",
                names.join(" / ")
            ))
        })
}

/// What `width_profile` writes (#389): `None` leaves the profile alone,
/// `Some(None)` makes the stroke uniform again, `Some(Some(_))` sets it.
/// Takes a preset name (`uniform`, `taper_start`, `taper_end`,
/// `taper_both`; `none` / `null` / `""` read as uniform), or custom width
/// points as `[{"t": 0, "width": 0}, {"t": 1, "width": 1}]` or
/// `[[0, 0], [1, 1]]` (position `0..=1` along the path, width as a
/// multiple of the stroke width), or `{"points": [...]}`.
#[allow(clippy::result_large_err)]
fn parse_width_profile(
    args: &BTreeMap<String, String>,
) -> Result<Option<Option<jian_ops_schema::style::StrokeWidthProfile>>, ToolOutcome> {
    use de_editor_core::fills::{custom_width_profile, WidthProfileChoice};
    let Some(raw) = args.get("width_profile") else {
        return Ok(None);
    };
    let text = raw.trim();
    if !text.starts_with(['[', '{']) {
        let wanted = text.to_ascii_lowercase().replace(['-', ' '], "_");
        let choice = match wanted.as_str() {
            "" | "null" | "none" | "uniform" | "auto" => WidthProfileChoice::Uniform,
            "taper_start" => WidthProfileChoice::TaperStart,
            "taper_end" => WidthProfileChoice::TaperEnd,
            "taper_both" => WidthProfileChoice::TaperBoth,
            _ => {
                return Err(invalid(format!(
                    "width_profile must be uniform / taper_start / taper_end / taper_both or a list of points, got {raw:?}"
                )))
            }
        };
        return Ok(Some(choice.profile()));
    }
    let bad = || {
        invalid(format!(
            "width_profile points must be [{{\"t\": 0..1, \"width\": 0..16}}, ...] or [[t, width], ...], got {raw:?}"
        ))
    };
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| bad())?;
    let list = match &value {
        serde_json::Value::Object(map) => map.get("points").and_then(|p| p.as_array()),
        other => other.as_array(),
    }
    .ok_or_else(bad)?;
    let point = |item: &serde_json::Value| -> Option<(f32, f32)> {
        let (t, width) = match item {
            serde_json::Value::Array(pair) if pair.len() == 2 => {
                (pair[0].as_f64()?, pair[1].as_f64()?)
            }
            serde_json::Value::Object(map) => {
                (map.get("t")?.as_f64()?, map.get("width")?.as_f64()?)
            }
            _ => return None,
        };
        (t.is_finite() && width.is_finite() && (0.0..=1.0).contains(&t) && width >= 0.0)
            .then_some((t as f32, width as f32))
    };
    let points: Option<Vec<(f32, f32)>> = list.iter().map(point).collect();
    let points = points.filter(|p| !p.is_empty()).ok_or_else(bad)?;
    // All-one points are a uniform stroke: the stroke loses its profile.
    Ok(Some(custom_width_profile(&points)))
}

/// What the width-profile check reads of a node.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StrokeTarget {
    kind: &'static str,
    line_or_path: bool,
    dashed: bool,
    profiled: bool,
}

impl StrokeTarget {
    fn of(node: &jian_ops_schema::node::PenNode) -> Self {
        use jian_ops_schema::node::PenNode;
        let fields = de_editor_core::fills::node_stroke_style(node);
        Self {
            kind: node.type_tag(),
            line_or_path: matches!(node, PenNode::Line(_) | PenNode::Path(_)),
            dashed: fields
                .as_ref()
                .and_then(|f| f.dash_pattern.as_deref())
                .is_some_and(|p| !p.is_empty()),
            profiled: fields
                .and_then(|f| f.width_profile)
                .is_some_and(|p| !p.stops().is_empty()),
        }
    }
}

/// Every node of the active page by id, the first in depth-first order
/// winning like `walkers::find_node`.
pub(crate) fn collect_stroke_targets(
    state: &de_editor_core::EditorState,
) -> BTreeMap<String, StrokeTarget> {
    fn walk(nodes: &[jian_ops_schema::node::PenNode], out: &mut BTreeMap<String, StrokeTarget>) {
        use de_editor_core::PenNodeExt;
        for node in nodes {
            out.entry(node.id_str().to_owned())
                .or_insert_with(|| StrokeTarget::of(node));
            if let Some(children) = node.children() {
                walk(children, out);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(state.active_children(), &mut out);
    out
}

/// Refuse, before anything is written, a width profile the node cannot
/// show (only lines and paths take one) and a profile together with a
/// dash (the profile paints as a filled outline, which has no dashes).
pub(crate) fn check_profile_write(
    target: Option<StrokeTarget>,
    style: &de_editor_core::fills::StrokeStyleWrite,
) -> Result<(), String> {
    let Some(target) = target else {
        return Ok(());
    };
    let sets_profile = matches!(&style.width_profile, Some(Some(_)));
    let keeps_profile = target.profiled && style.width_profile.is_none();
    let dash_after = match &style.dash_pattern {
        Some(pattern) => !pattern.is_empty(),
        None => target.dashed,
    };
    if sets_profile && !target.line_or_path {
        return Err(format!(
            "width_profile applies to lines and paths only; this node is a {}",
            target.kind
        ));
    }
    let writes_dash = matches!(&style.dash_pattern, Some(pattern) if !pattern.is_empty());
    if (sets_profile && dash_after) || (keeps_profile && writes_dash) {
        return Err(
            "a width profile paints as a filled outline, which cannot be dashed: set \
             dash_pattern to \"none\" (in the same call to change both) or drop the \
             width_profile (\"uniform\")"
                .into(),
        );
    }
    Ok(())
}

fn invalid(message: String) -> ToolOutcome {
    ToolOutcome::Err(ToolErrorCode::InvalidArgument, message)
}

// `ToolOutcome` is the shared MCP outcome type, as in `parse_opt_bool`.
#[allow(clippy::result_large_err)]
pub(crate) fn parse_stroke_style_args(
    args: &BTreeMap<String, String>,
) -> Result<de_editor_core::fills::StrokeStyleWrite, ToolOutcome> {
    use jian_ops_schema::style::{StrokeCap, StrokeJoin};
    let mut style = de_editor_core::fills::StrokeStyleWrite::default();
    if let Some(raw) = args.get("cap") {
        style.cap = Some(match raw.trim().to_ascii_lowercase().as_str() {
            // `butt` is the SVG / CSS spelling of the schema's `none`.
            "none" | "butt" => StrokeCap::None,
            "round" => StrokeCap::Round,
            "square" => StrokeCap::Square,
            _ => {
                return Err(invalid(format!(
                    "cap must be one of none (butt) / round / square, got {raw:?}"
                )))
            }
        });
    }
    if let Some(raw) = args.get("join") {
        style.join = Some(match raw.trim().to_ascii_lowercase().as_str() {
            "miter" => StrokeJoin::Miter,
            "round" => StrokeJoin::Round,
            "bevel" => StrokeJoin::Bevel,
            _ => {
                return Err(invalid(format!(
                    "join must be one of miter / round / bevel, got {raw:?}"
                )))
            }
        });
    }
    if let Some(raw) = args.get("dash_pattern") {
        style.dash_pattern = Some(parse_dash_pattern(raw)?);
    }
    if let Some(raw) = args.get("dash_offset") {
        match raw.trim().parse::<f32>() {
            Ok(v) if v.is_finite() => style.dash_offset = Some(v),
            _ => {
                return Err(invalid(format!(
                    "dash_offset must be a finite number, got {raw:?}"
                )))
            }
        }
    }
    style.width_profile = parse_width_profile(args)?;
    style.stroke_start = parse_end(args, "stroke_start")?;
    style.stroke_end = parse_end(args, "stroke_end")?;
    if let Some(raw) = args.get("miter_limit") {
        match raw.trim().parse::<f32>() {
            Ok(v) if v.is_finite() && (1.0..=MAX_MITER_LIMIT).contains(&v) => {
                style.miter_limit = Some(v)
            }
            _ => {
                return Err(invalid(format!(
                    "miter_limit must be a number from 1 to {MAX_MITER_LIMIT}, got {raw:?}"
                )))
            }
        }
    }
    if style.is_empty() {
        return Err(ToolOutcome::Err(
            ToolErrorCode::MissingArgument,
            "set at least one of cap / join / dash_pattern / dash_offset / stroke_start / stroke_end / miter_limit / width_profile".into(),
        ));
    }
    if !style.is_valid() {
        return Err(invalid(
            "dash_pattern lengths must be finite, non-negative and not all zero".into(),
        ));
    }
    Ok(style)
}

/// `"4 2"`, `"4,2"` or `"[4, 2]"`; `""`, `"none"` or `"solid"` clears.
#[allow(clippy::result_large_err)]
fn parse_dash_pattern(raw: &str) -> Result<Vec<f32>, ToolOutcome> {
    let trimmed = raw
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim();
    if trimmed.is_empty() || matches!(trimmed.to_ascii_lowercase().as_str(), "none" | "solid") {
        return Ok(Vec::new());
    }
    trimmed
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.parse::<f32>().map_err(|_| {
                invalid(format!(
                    "dash_pattern must be a list of numbers, got {raw:?}"
                ))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn ends_and_miter_limit_parse_and_spellings_are_forgiving() {
        let style = parse_stroke_style_args(&args(&[
            ("stroke_start", "Reversed-Triangle"),
            ("stroke_end", "butt"),
            ("miter_limit", "10"),
        ]))
        .expect("style");
        assert_eq!(
            style.stroke_start,
            Some(Some(StrokeEndCap::ReversedTriangle))
        );
        assert_eq!(style.stroke_end, Some(Some(StrokeEndCap::None)));
        assert_eq!(style.miter_limit, Some(10.0));
    }

    #[test]
    fn bad_ends_and_limits_are_refused_with_the_allowed_names() {
        let Err(ToolOutcome::Err(code, message)) =
            parse_stroke_style_args(&args(&[("stroke_end", "arrow")]))
        else {
            panic!("unknown end accepted");
        };
        assert_eq!(code, ToolErrorCode::InvalidArgument);
        assert!(message.contains("triangle_arrow"), "{message}");
        for limit in ["0.5", "101", "nan"] {
            assert!(
                parse_stroke_style_args(&args(&[("miter_limit", limit)])).is_err(),
                "{limit}"
            );
        }
    }

    #[test]
    fn an_end_resets_to_unset_so_it_falls_back_to_cap() {
        for spelling in ["null", "auto", "Unset", "cap", ""] {
            let style = parse_stroke_style_args(&args(&[("stroke_end", spelling)]))
                .unwrap_or_else(|_| panic!("{spelling:?} refused"));
            assert_eq!(style.stroke_end, Some(None), "{spelling:?}");
            assert_eq!(style.stroke_start, None, "{spelling:?} touched the start");
            assert!(!style.is_empty());
        }
        // Applied to a node, the end goes back to absent.
        let mut node: jian_ops_schema::node::PenNode = serde_json::from_str(
            r#"{"type":"line","id":"l","x2":10,"y2":0,"stroke":{"thickness":1,"cap":"square","strokeEnd":"diamond"}}"#,
        )
        .expect("node");
        let write = parse_stroke_style_args(&args(&[("stroke_end", "null")])).expect("style");
        assert!(de_editor_core::fills::set_stroke_style(&mut node, &write));
        let fields = de_editor_core::fills::node_stroke_style(&node).expect("stroke");
        assert_eq!(fields.stroke_end, None);
        assert_eq!(
            de_editor_core::stroke_geometry::StrokeEnds::from_parts(
                fields.stroke_start,
                fields.stroke_end,
                fields.cap.as_ref()
            ),
            None,
            "the end falls back to the square cap, which the backends draw"
        );
    }
}
