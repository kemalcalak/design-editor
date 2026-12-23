//! Overlapping siblings (#265): two children of one parent whose laid-out
//! boxes cover each other, the case where wrapped text grows down over the
//! line below it. `snapshot_layout` reports them as `overlaps <id>` problems
//! and `batch_design` warns about the pairs a write creates.
//!
//! Only pairs that read as a mistake count, the same rules the
//! orchestrator's text-collision check uses: one side is visible text (a
//! near-transparent watermark numeral does not count), both axes overlap by
//! more than a few px, the overlap covers a real share of the smaller box,
//! and no non-text box holds the other whole, so backgrounds, cards and
//! full-bleed images behind their content stay quiet. Page roots are left to
//! root placement (#37).

use std::collections::{BTreeMap, HashSet};

use de_editor_core::root_diff::{affected_roots, AffectedPage};
use de_editor_core::shared_state::SharedState;
use de_editor_core::{EditorCommand, EditorState, PenNodeExt};
use jian_ops_schema::node::PenNode;
use jian_scene::layout_scene::{NodeKind, SceneNode};

use super::layout_problems::Area;

/// Both axes must overlap by more than this many document px. This and the
/// two below match `de-orchestrator/src/text_collision.rs`.
const MIN_AXIS_OVERLAP_PX: f32 = 4.0;
/// The overlap must cover more than this share of the smaller box.
const MIN_OVERLAP_AREA_RATIO: f32 = 0.25;
/// Text at or below this opacity is a watermark, not a label.
const WATERMARK_MAX_OPACITY: f32 = 0.15;

fn is_visible_text(node: &SceneNode) -> bool {
    matches!(node.kind, NodeKind::Text)
        && node.opacity > WATERMARK_MAX_OPACITY
        && node.text.as_deref().is_some_and(|t| !t.trim().is_empty())
}

fn overlaps(a: &SceneNode, b: &SceneNode) -> bool {
    if a.hidden || b.hidden || !(is_visible_text(a) || is_visible_text(b)) {
        return false;
    }
    let (pa, pb) = (Area::painted(a), Area::painted(b));
    if pa.width() <= 0.0 || pa.height() <= 0.0 || pb.width() <= 0.0 || pb.height() <= 0.0 {
        return false;
    }
    // A shape holding the other whole is its background, card or image; a
    // text box holding another node is still a collision.
    if (pa.contains(pb) && !is_visible_text(a)) || (pb.contains(pa) && !is_visible_text(b)) {
        return false;
    }
    let shared = pa.intersect(pb);
    if shared.width() <= MIN_AXIS_OVERLAP_PX || shared.height() <= MIN_AXIS_OVERLAP_PX {
        return false;
    }
    let smaller = (pa.width() * pa.height()).min(pb.width() * pb.height());
    shared.width() * shared.height() > smaller * MIN_OVERLAP_AREA_RATIO
}

/// For one sibling list: each node id → the siblings it overlaps.
pub(crate) fn sibling_overlaps(siblings: &[SceneNode]) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (i, a) in siblings.iter().enumerate() {
        for b in &siblings[i + 1..] {
            if overlaps(a, b) {
                out.entry(a.id.clone()).or_default().push(b.id.clone());
                out.entry(b.id.clone()).or_default().push(a.id.clone());
            }
        }
    }
    out
}

/// Every overlapping sibling pair under the page roots, as `(a, b)` with
/// `a < b` so two layouts compare.
pub(crate) fn overlapping_pairs(roots: &[SceneNode]) -> Vec<(String, String)> {
    fn walk(siblings: &[SceneNode], out: &mut Vec<(String, String)>) {
        for (i, a) in siblings.iter().enumerate() {
            for b in &siblings[i + 1..] {
                if overlaps(a, b) {
                    let pair = if a.id <= b.id {
                        (a.id.clone(), b.id.clone())
                    } else {
                        (b.id.clone(), a.id.clone())
                    };
                    out.push(pair);
                }
            }
        }
        for node in siblings {
            walk(&node.children, out);
        }
    }
    let mut out = Vec::new();
    for root in roots {
        walk(&root.children, &mut out);
    }
    out
}

pub(crate) fn pairs_in(state: &EditorState) -> HashSet<(String, String)> {
    let scene = de_pen_loader::editor_state_to_layout_scene(state);
    scene
        .pages
        .iter()
        .flat_map(|page| overlapping_pairs(&page.children))
        .collect()
}

/// The pairs of `trial` that `state` does not have, laying out only the
/// roots the write reached: every other root has the pairs it had. On a
/// large document two layouts of every page cost far more than the write.
fn pairs_created_in(
    state: &EditorState,
    trial: &EditorState,
    affected: &[AffectedPage],
) -> Vec<(String, String)> {
    let mut created: HashSet<(String, String)> = affected
        .iter()
        .flat_map(|page| pairs_of_roots(trial, page.page_index, &page.roots))
        .collect();
    if created.is_empty() {
        return Vec::new();
    }
    // A pair is old when the two overlapped anywhere before: in the earlier
    // form of the same root, or in another root that held both.
    for (index, roots) in page_roots(state).into_iter().enumerate() {
        let holding: HashSet<String> = roots
            .iter()
            .filter(|root| {
                // The earlier form of a root the write reached.
                if affected
                    .iter()
                    .any(|page| page.roots.contains(root.id_str()))
                {
                    return true;
                }
                let mut ids = HashSet::new();
                collect_scene_ids(root, &mut ids);
                created
                    .iter()
                    .any(|(a, b)| holds(&ids, a) && holds(&ids, b))
            })
            .map(|root| root.id_str().to_string())
            .collect();
        if !holding.is_empty() {
            for pair in pairs_of_roots(state, index, &holding) {
                created.remove(&pair);
            }
        }
    }
    created.into_iter().collect()
}

fn pairs_of_roots(
    state: &EditorState,
    page: usize,
    roots: &HashSet<String>,
) -> Vec<(String, String)> {
    let scene = de_pen_loader::editor_state_to_page_roots_layout_scene(state, page, roots);
    scene
        .pages
        .get(page)
        .map(|page| overlapping_pairs(&page.children))
        .unwrap_or_default()
}

fn page_roots(state: &EditorState) -> Vec<&[PenNode]> {
    match state.doc.pages.as_deref() {
        Some(pages) => pages.iter().map(|page| page.children.as_slice()).collect(),
        None => vec![state.doc.children.as_slice()],
    }
}

fn collect_scene_ids<'a>(node: &'a PenNode, out: &mut HashSet<&'a str>) {
    out.insert(node.id_str());
    for child in node.children().into_iter().flatten() {
        collect_scene_ids(child, out);
    }
}

/// Whether a scene id belongs to a root with these node ids: the node itself,
/// or content of one of its instances (`instance__child`).
fn holds(ids: &HashSet<&str>, scene_id: &str) -> bool {
    ids.contains(scene_id)
        || scene_id
            .match_indices("__")
            .any(|(at, _)| ids.contains(&scene_id[..at]))
}

/// `"<a> overlaps <b>"` for each overlapping sibling pair that applying
/// `cmd` to `state` creates. Pairs already there are not repeated, so
/// layers someone stacked on purpose stay quiet; `allowOverlap` skips the
/// check.
pub(crate) fn new_overlap_warnings(state: &SharedState, cmd: &EditorCommand) -> Vec<String> {
    let mut trial = state.clone();
    // Nobody undoes the trial, so its lines record no steps.
    trial.begin_write_run();
    if !trial.apply(cmd.clone()) {
        return Vec::new();
    }
    let mut created: Vec<(String, String)> = match affected_roots(state, &trial) {
        Some(affected) => pairs_created_in(state, &trial, &affected),
        None => {
            let before = pairs_in(state);
            pairs_in(&trial)
                .into_iter()
                .filter(|pair| !before.contains(pair))
                .collect()
        }
    };
    created.sort();
    created
        .into_iter()
        .map(|(a, b)| format!("{a} overlaps {b}"))
        .collect()
}
