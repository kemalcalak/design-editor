//! `batch_design` MCP tool — emits TS's `{ results:[{binding,nodeId}],
//! nodeCount }` for the operations path.
//!
//! Split out of `batch_design.rs` (at the 800-line cap) because this needs a
//! document snapshot. TS's `runBatchDesignDsl` returns each binding's inserted
//! node id in-process; Rust defers id allocation to the host apply
//! (`cmd_insert_subtree` remaps every id). For a single-user localhost MCP the
//! tool's snapshot == the live doc at apply, and the apply runs the EXACT same
//! allocation (`remap_subtree_ids_mapping`), so the tool can PREDICT the
//! host-assigned ids off a CLONE of the forest and report them — while the
//! emitted `InsertSubtree` command is unchanged. Non-operations / Direct /
//! parse-error paths fall back to the flat `dispatch_batch_design`.

use std::collections::{BTreeMap, HashSet};

use de_editor_core::command_node::remap_subtree_ids_mapping;
use de_editor_core::shared_state::SharedState;
use de_editor_core::{EditorState, NodeId, PenNodeExt};
use jian_ops_schema::node::PenNode;
use jian_ops_schema::promote::PromoteNote;
use serde_json::{json, Value};

use super::batch_design::{
    dispatch_batch_design, expand_script_arg, parse_operations, select_batch_input, BatchInputKind,
    ParsedOperations,
};
use super::batch_design_dsl::InsertTargets;
use super::batch_direct_ops::is_direct_image_operation;
use super::batch_page::optional_page_id;
use super::{EditorCommand, McpTool, ToolErrorCode, ToolOutcome};

/// `batch_design` — insert a node forest in one shot. Holds a document snapshot
/// (page node sets + the doc-wide id state) so the operations path can report
/// the TS result; the mutation still flows through `EditorCommand::InsertSubtree`.
pub struct BatchDesign {
    /// Full editor-state snapshot, shared with the request (#456) — the
    /// multi-op DSL program executor (`batch_program.rs`) simulates each
    /// program line on it, copying it at the first write; any failing line
    /// rolls back the whole batch (the agent-facing transactional
    /// contract).
    state: SharedState,
    /// Report overlapping siblings the write creates (#265). Off by
    /// default: the MCP host turns it on; the in-app design agent has its
    /// own collision check and calls this on the UI thread, where a trial
    /// apply and two layout passes per write would stall frames.
    overlap_warnings: bool,
}

impl McpTool for BatchDesign {
    fn name(&self) -> &str {
        "batch_design"
    }
    fn call(&self, args: &BTreeMap<String, String>) -> ToolOutcome {
        let outcome = self.call_without_overlap_warnings(args);
        // Overlapping siblings the write creates come back as warnings
        // (#265); script expansion re-enters `call_without_overlap_warnings`,
        // so this runs once per call.
        let check = self.overlap_warnings && !super::root_placement::allow_overlap(args);
        match &outcome {
            ToolOutcome::OkJsonWithCommand(_, cmd) if check => {
                let warnings = super::layout_overlaps::new_overlap_warnings(&self.state, cmd);
                super::batch_design::with_warnings(outcome, warnings)
            }
            _ => outcome,
        }
    }
}

impl BatchDesign {
    fn call_without_overlap_warnings(&self, args: &BTreeMap<String, String>) -> ToolOutcome {
        // `script` must be gated BEFORE the `operations` shortcut below —
        // otherwise a caller that (invalidly) sends both `script` and
        // `operations` would silently run the `operations` path instead of
        // hitting the mutual-exclusion error. Expansion re-enters `call`
        // with `operations` set so the script path reports through the
        // exact same rich `results[]`/`nodeCount` envelope as a hand-authored
        // `operations` program.
        if let Some(result) = expand_script_arg(args) {
            return match result {
                Ok((forwarded, notes)) => super::batch_design::with_warnings(
                    self.call_without_overlap_warnings(&forwarded),
                    notes,
                ),
                Err(outcome) => outcome,
            };
        }
        let input = match select_batch_input(args) {
            Ok(input) => input,
            Err((code, message)) => return ToolOutcome::Err(code, message),
        };
        if input == BatchInputKind::NodesJson {
            return dispatch_batch_design(args, None);
        }
        let Some(operations) = args.get("operations") else {
            return ToolOutcome::Err(
                ToolErrorCode::MissingArgument,
                "operations argument is missing".into(),
            );
        };
        // A one-line write into an instance (`U("inst/child", …)`) needs the
        // snapshot to resolve its path (#166): run it as a program.
        // Component-property values (#367) are checked against their masters
        // and merged by name, which also needs the snapshot.
        if super::batch_program_instance::single_line_targets_instance(&self.state, operations)
            || operations.contains("\"props\"")
            || operations.contains("\"variant\"")
            // Slot names (#376) resolve against the component too.
            || super::batch_program_slots::mentions_slots(operations)
            // An instance may name a component set (#368): the simulator
            // points it at its variant master and checks the variant.
            || (operations.contains("\"ref\"")
                && !de_editor_core::component_set::SetIndex::build(&self.state.doc).is_empty())
        {
            return super::batch_program::run_batch_design_program(
                self.state.clone(),
                operations,
                args,
            );
        }
        match parse_operations(operations) {
            Ok(ParsedOperations::Insert {
                targets,
                nodes,
                count: _,
                bindings,
                authored_roots,
                promoted,
            }) => self.insert_with_result(
                args,
                InsertedForest {
                    targets,
                    nodes,
                    bindings,
                    authored_roots,
                },
                promoted,
            ),
            // G() needs the document snapshot to size the generated image to
            // its target slot. The flat direct parser has no parent geometry,
            // so route even a single G through the program simulator.
            Ok(ParsedOperations::Direct(_)) if is_direct_image_operation(operations) => {
                super::batch_program::run_batch_design_program(self.state.clone(), operations, args)
            }
            // Other single direct ops keep the flat command-per-op shape.
            Ok(ParsedOperations::Direct(_)) => dispatch_batch_design(args, None),
            // Everything else — multi-line MIXED programs, per-line parse
            // failures — runs the DSL program executor. Transactional by
            // default (any failing line rolls back the whole batch);
            // internal callers may opt into TS best-effort via
            // `_line_policy` (see `batch_program.rs` module docs).
            Err(_) => {
                super::batch_program::run_batch_design_program(self.state.clone(), operations, args)
            }
        }
    }
}

pub fn batch_design_snapshot(state: &EditorState) -> BatchDesign {
    batch_design_shared(SharedState::copied(state))
}

/// [`batch_design_snapshot`] over a state the caller already shares: no
/// copy until the program writes (#456).
pub fn batch_design_shared(state: SharedState) -> BatchDesign {
    BatchDesign {
        state,
        overlap_warnings: false,
    }
}

impl BatchDesign {
    /// Also report overlapping siblings the write creates (#265).
    pub fn with_overlap_warnings(mut self) -> Self {
        self.overlap_warnings = true;
        self
    }
}

impl BatchDesign {
    /// An instance written against a master from this same program names
    /// it (and its children in `descendants`) by binding or authored id;
    /// point it at the ids that land (#366). A document id always means that
    /// node, so an existing master is never hijacked.
    fn retarget_instances(
        &self,
        nodes: &mut [PenNode],
        map: &[(String, String)],
        authored_roots: &BTreeMap<String, String>,
    ) {
        // `.rev()` so the first remap entry of a repeated old id wins, as
        // the program executor's alias table does.
        let fresh_ids: BTreeMap<&str, &str> = map
            .iter()
            .rev()
            .map(|(old, new)| (old.as_str(), new.as_str()))
            .collect();
        let fresh = |id: &str| {
            let id = authored_roots.get(id).map_or(id, String::as_str);
            fresh_ids.get(id).map(|fresh| (*fresh).to_string())
        };
        // One lookup per instance, so collect the ids once.
        let existing = self.state.collect_node_ids();
        let target = |id: &str| {
            if existing.contains(&NodeId::new(id)) {
                None
            } else {
                fresh(id)
            }
        };
        let ids = super::import_ids::Lookups {
            target: &target,
            path: &fresh,
        };
        super::import_ids::retarget_instances(nodes, &ids);
    }

    /// Whether a node or page of the document has this id.
    fn exists(&self, id: &str) -> bool {
        self.state.uses_any_id(&HashSet::from([id]))
    }

    fn insert_with_result(
        &self,
        args: &BTreeMap<String, String>,
        forest: InsertedForest,
        promoted: Vec<PromoteNote>,
    ) -> ToolOutcome {
        let InsertedForest {
            mut targets,
            mut nodes,
            bindings,
            authored_roots,
        } = forest;
        let post_processed = args
            .get("postProcess")
            .or_else(|| args.get("post_process"))
            .is_some_and(|raw| matches!(raw.trim(), "true" | "1"));
        // Unknown external parents are intentionally downgraded to document
        // root later in this function, so choose the refine scope from the
        // destination that will actually be emitted rather than merely from
        // whether the parsed id is syntactically real.
        let unknown_parent = targets.existing.is_real() && !self.exists(targets.existing.as_str());
        if post_processed {
            for (index, node) in nodes.iter_mut().enumerate() {
                if unknown_parent || targets.is_page_root(index) {
                    let _ = de_editor_core::command_refine::refine_subtree(node);
                } else {
                    let _ = de_editor_core::command_refine::refine_child_subtree(node);
                }
            }
        }
        let Some(seed0) = self.state.next_node_id_seed() else {
            return dispatch_batch_design(args, None); // id-space exhausted → flat path
        };
        let mut seed = seed0;
        // Every counter from the seed on is free, so only the fresh ids could
        // meet each other.
        let mut taken = HashSet::new();
        // Assign unique ids to the forest IN PLACE (from the snapshot's
        // max-id+1, so free vs the snapshot), then emit them as AUTHORED ids
        // the host PRESERVES (`InsertAuthoredSubtree`) rather than remaps. So
        // the reported ids are EXACTLY what lands in the doc — or, if the doc
        // changed between this snapshot and the apply (e.g. a concurrent edit
        // on the live desktop canvas) so an id now collides, the apply REJECTS
        // and the response is demoted to an error. Never silently-wrong ids.
        // (For the no-collision case the ids equal what `InsertSubtree`'s remap
        // would have produced, so the on-canvas result is unchanged.)
        let Some(map) = remap_subtree_ids_mapping(&mut nodes, &mut seed, &mut taken) else {
            return dispatch_batch_design(args, None);
        };
        if nodes
            .iter()
            .any(super::batch_program_instance::subtree_has_instance)
        {
            self.retarget_instances(&mut nodes, &map, &authored_roots);
        }

        // Each binding-node carries its binding as its pre-assignment authored
        // id, so map entries whose old id is a binding give binding -> new id.
        let binding_set: HashSet<&String> = bindings.iter().collect();
        let results: Vec<Value> = map
            .iter()
            .filter(|(old, _)| binding_set.contains(old))
            .map(|(old, new)| json!({ "binding": old, "nodeId": new }))
            .collect();

        // TS nodeCount = countNodes(getDocChildren(doc, pageId)) AFTER insert =
        // target page's pre-insert node count + every inserted node (map.len()).
        let base = self.resolve_page(args).map(count_forest).unwrap_or(0);
        let node_count = base + map.len();

        // Phase E3 — report the legacy role frames normalized into widget
        // nodes. Omitted entirely (so the result is byte-identical to before)
        // when nothing was promoted, which is the common case.
        let mut result = json!({ "results": results, "nodeCount": node_count });
        if post_processed {
            result["postProcessed"] = Value::Bool(true);
        }
        if !promoted.is_empty() {
            let notes: Vec<Value> = promoted
                .iter()
                .map(|n| json!({ "nodeId": n.node_id, "fromRole": n.from_role, "to": n.to }))
                .collect();
            result["promoted"] = json!(notes);
        }
        // A parent ref that is NEITHER a binding NOR a node in the snapshot
        // (a weak model copies the `sec` example binding as its first line's
        // parent) would fail the host's existence check and sink the WHOLE
        // otherwise-valid program (measured: an orchestrator stats subtask
        // retried its complete 4-card program away over a phantom `sec`).
        // Insert at the root instead and say so — the section coalesce /
        // finalize passes reparent stray roots anyway.
        if unknown_parent {
            result["warnings"] = json!([format!(
                "parent '{}' does not exist — inserted at the document root instead",
                targets.existing.as_str()
            )]);
            targets.existing = NodeId::NONE;
        }
        let hoist = super::batch_design::hoist_generation_state(&mut nodes);
        let inserts = targets
            .split(nodes)
            .into_iter()
            .map(|(parent_id, nodes)| EditorCommand::InsertAuthoredSubtree {
                nodes,
                parent_id,
                page_id: optional_page_id(args),
            })
            .collect();
        ToolOutcome::OkJsonWithCommand(
            result.to_string(),
            super::batch_design::with_hoisted_inserts(hoist, inserts),
        )
    }

    /// Resolve the target page for the node-count base, mirroring the host's
    /// `command_apply::command_page_index` (id-match → numeric index → active).
    fn resolve_page(&self, args: &BTreeMap<String, String>) -> Option<&[PenNode]> {
        let doc = &self.state.doc;
        let Some(pages) = doc.pages.as_ref().filter(|pages| !pages.is_empty()) else {
            // A document without pages is the one page `0`.
            return match optional_page_id(args).as_deref().map(str::trim) {
                None | Some("") | Some("0") => Some(doc.children.as_slice()),
                Some(_) => None,
            };
        };
        let page = match optional_page_id(args)
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            None => pages.get(self.state.ui.active_page_index.min(pages.len() - 1)),
            Some(raw) => pages
                .iter()
                .find(|p| p.id == raw)
                .or_else(|| raw.parse::<usize>().ok().and_then(|idx| pages.get(idx))),
        };
        page.map(|page| page.children.as_slice())
    }
}

/// Count every node in a forest (TS `countNodes`).
fn count_forest(nodes: &[PenNode]) -> usize {
    nodes.iter().map(count_subtree).sum()
}

fn count_subtree(node: &PenNode) -> usize {
    1 + node
        .children()
        .map(|children| children.iter().map(count_subtree).sum::<usize>())
        .unwrap_or(0)
}

/// The parsed forest `insert_with_result` lands.
struct InsertedForest {
    targets: InsertTargets,
    nodes: Vec<PenNode>,
    bindings: Vec<String>,
    authored_roots: BTreeMap<String, String>,
}
