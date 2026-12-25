//! Figma `STAR` → parametric star polygon (#87).
//!
//! A Figma star carries its point count (`count`) and inner radius
//! (`starInnerScale`, a fraction of the outer radius). It used to be
//! flattened into a path, losing both; it now becomes a `PolygonNode`
//! with `polygon_count` + `inner_radius`, which the editor paints with
//! the same box-fitted geometry Figma uses.
//!
//! A rounded star keeps its `cornerRadius` and `cornerSmoothing` (#389):
//! the editor rounds every outer tip and inner valley the way Figma does,
//! through the shared `de_editor_core::corner_geometry` (see "Corner
//! smoothing, rounded vertices and drawing constraints" in
//! `crates/CLAUDE.md` for why de-figma depends on de-editor-core).
//!
//! Masking stars keep the vector path: the vector converter owns Figma's
//! path-mask semantics.

use crate::common::{
    common_props, map_corner_smoothing, resolve_height, resolve_width, ConversionContext,
};
use crate::kiwi::FigValue;
use crate::mappers::{map_figma_effects, map_figma_fills, map_figma_stroke};
use crate::mask::figma_mask_type;
use crate::tree::TreeNode;
use jian_ops_schema::node::{PenNode, PolygonNode};

use de_editor_core::star_shape::{clamp_star_inner_radius, STAR_DEFAULT_INNER_RADIUS};

/// True when `figma` is a star the parametric polygon reproduces.
pub(crate) fn is_parametric_star(figma: &FigValue) -> bool {
    figma.get_str("type") == Some("STAR")
        && figma
            .get_f64("count")
            .is_some_and(|c| c.is_finite() && c >= 3.0)
        && figma_mask_type(figma).is_none()
}

/// Convert a parametric Figma star (see [`is_parametric_star`]).
pub(crate) fn convert_star(
    tree: &TreeNode,
    parent_stack_mode: Option<&str>,
    ctx: &mut ConversionContext<'_>,
) -> PenNode {
    let id = ctx.generate_id();
    let figma = &tree.figma;
    let points = figma
        .get_f64("count")
        .unwrap_or(5.0)
        .round()
        .clamp(3.0, 100.0) as u32;
    let inner_radius = figma
        .get_f64("starInnerScale")
        .and_then(clamp_star_inner_radius)
        .unwrap_or(STAR_DEFAULT_INNER_RADIUS);
    let corner_radius = figma
        .get_f64("cornerRadius")
        .filter(|r| r.is_finite() && *r > 0.0);
    let corner_smoothing = corner_radius
        .map(|_| map_corner_smoothing(figma))
        .filter(|s| *s > 0.0);
    PenNode::Polygon(PolygonNode {
        corner_smoothing,
        base: common_props(figma, id),
        polygon_count: points,
        width: Some(resolve_width(figma, parent_stack_mode, ctx)),
        height: Some(resolve_height(figma, parent_stack_mode, ctx)),
        corner_radius,
        inner_radius: Some(inner_radius),
        fill: map_figma_fills(figma.get_array("fillPaints")),
        stroke: map_figma_stroke(figma),
        effects: map_figma_effects(figma.get_array("effects")),
        state: None,
        bindings: None,
        events: None,
        lifecycle: None,
        semantics: None,
        gestures: None,
        route: None,
        // Figma import never authors responsive size constraints.
        limits: Default::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::FigLayoutMode;
    use std::collections::HashMap;

    fn obj(pairs: Vec<(&str, FigValue)>) -> FigValue {
        FigValue::Object(pairs.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }

    fn star(extra: Vec<(&str, FigValue)>) -> TreeNode {
        let mut pairs = vec![
            ("type", FigValue::Str("STAR".into())),
            ("name", FigValue::Str("Star 1".into())),
            (
                "size",
                obj(vec![
                    ("x", FigValue::Float(80.0)),
                    ("y", FigValue::Float(60.0)),
                ]),
            ),
            ("count", FigValue::Uint(7)),
            ("starInnerScale", FigValue::Float(0.5)),
        ];
        pairs.extend(extra);
        TreeNode {
            figma: obj(pairs),
            children: vec![],
        }
    }

    fn without(mut tree: TreeNode, key: &str) -> TreeNode {
        if let FigValue::Object(fields) = &mut tree.figma {
            fields.retain(|(k, _)| &**k != key);
        }
        tree
    }

    fn ctx<'tree>() -> ConversionContext<'tree> {
        ConversionContext {
            component_map: HashMap::new(),
            symbol_tree: HashMap::new(),
            warnings: Vec::new(),
            id_counter: 1,
            blobs: Vec::new(),
            layout_mode: FigLayoutMode::Preserve,
            instance_assignments: HashMap::new(),
            instance_expansions: Default::default(),
            expanding: crate::expansion::Expansion::default(),
            links: None,
        }
    }

    #[test]
    fn a_figma_star_keeps_its_point_count_and_inner_radius() {
        let tree = star(vec![]);
        let mut ctx = ctx();
        let node = crate::converters::convert_node(&tree, None, &mut ctx).expect("star converts");
        let PenNode::Polygon(polygon) = node else {
            panic!("expected a star polygon, got {node:?}");
        };
        assert_eq!(polygon.polygon_count, 7);
        assert_eq!(polygon.inner_radius, Some(0.5));
        assert_eq!(polygon.base.name.as_deref(), Some("Star 1"));
    }

    #[test]
    fn star_fields_are_clamped_and_defaulted() {
        let tree = without(without(star(vec![]), "starInnerScale"), "count");
        let tree = TreeNode {
            figma: match tree.figma {
                FigValue::Object(mut fields) => {
                    fields.push(("count".into(), FigValue::Uint(400)));
                    FigValue::Object(fields)
                }
                other => other,
            },
            children: vec![],
        };
        let mut ctx = ctx();
        let PenNode::Polygon(polygon) = convert_star(&tree, None, &mut ctx) else {
            panic!("expected a polygon");
        };
        assert_eq!(polygon.polygon_count, 100);
        assert_eq!(polygon.inner_radius, Some(STAR_DEFAULT_INNER_RADIUS));
    }

    #[test]
    fn a_rounded_figma_star_stays_a_rounded_star() {
        let tree = star(vec![
            ("cornerRadius", FigValue::Float(4.0)),
            ("cornerSmoothing", FigValue::Float(0.5)),
        ]);
        assert!(is_parametric_star(&tree.figma));
        let mut ctx = ctx();
        let node = crate::converters::convert_node(&tree, None, &mut ctx).expect("star converts");
        let PenNode::Polygon(polygon) = node else {
            panic!("expected a rounded star polygon, got {node:?}");
        };
        assert_eq!(polygon.corner_radius, Some(4.0));
        assert_eq!(polygon.corner_smoothing, Some(0.5));
        assert_eq!(polygon.inner_radius, Some(0.5));
        // Smoothing without a radius rounds nothing, so it is not written.
        let flat = star(vec![("cornerSmoothing", FigValue::Float(0.6))]);
        let PenNode::Polygon(polygon) = convert_star(&flat, None, &mut ctx) else {
            panic!("expected a polygon");
        };
        assert_eq!(polygon.corner_radius, None);
        assert_eq!(polygon.corner_smoothing, None);
    }

    #[test]
    fn masking_or_countless_stars_stay_vector() {
        assert!(is_parametric_star(&star(vec![]).figma));
        let masking = star(vec![("mask", FigValue::Bool(true))]);
        assert!(!is_parametric_star(&masking.figma));
        assert!(!is_parametric_star(&without(star(vec![]), "count").figma));
    }
}
