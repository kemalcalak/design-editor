//! The UI thread's side of one live write: apply the command, repair the
//! part it touched, and register what the canvas animates and follows.
//! Split out of `mcp_live.rs` to keep the spine under the 800-line cap.

use std::collections::HashSet;

use de_editor_core::pen_node_ext::PenNodeExt;
use jian_ops_schema::node::PenNode;

use super::*;

impl McpLiveServer {
    /// Apply one `UiRequest::Apply` and answer it.
    pub(super) fn pump_apply(
        &mut self,
        state: &mut EditorState,
        tool_name: &str,
        cmd: EditorCommand,
        unplaced: Option<Box<UnplacedWrite>>,
        ack: &SyncSender<WriteAnswer>,
        outcome: &mut McpPumpOutcome,
    ) {
        let cmd = match unplaced {
            Some(fallback) if fallback.revision != state.document_revision() => fallback.command,
            _ => cmd,
        };
        let layout_dirty = command_invalidates_layout(&cmd);
        // Snapshot BEFORE apply, only for the one tool the canvas
        // radar-scan cares about — `design_agent_tools.rs`'s
        // `should_register_batch_reveals` gates the in-app
        // design-agent loop's reveal registration the exact same
        // way, for the exact same reason (every other write tool
        // is a targeted property tweak, not a "generation").
        let (ids_before, baseline, roots_before) = timed(Phase::UiRepairs, || {
            (
                (tool_name == "batch_design")
                    .then(|| crate::design_agent_tools::collect_active_node_ids(state)),
                crate::mcp_serve::baseline_for_write(tool_name, state, self.snapshot_anchor.doc()),
                // Only content tools add boards worth following; page
                // tools (duplicate, reorder, delete) and document swaps
                // add or shuffle roots the agent is not working on.
                de_mcp::root_placement::places_new_roots(tool_name).then(|| page_root_ids(state)),
            )
        });
        let revision_before = state.document_revision();
        // The undo step shares with the snapshot this call was computed on,
        // so a first edit does not copy the document for its history.
        let shared = self.snapshot_anchor.doc().cloned();
        let answer = timed(Phase::UiApply, || {
            WriteAnswer::of(state, |state| {
                state.with_history_sharing(shared, |state| state.apply(cmd))
            })
        });
        let applied = answer.applied;
        if applied {
            timed(Phase::UiRepairs, || {
                let write_repairs = baseline.is_some_and(|baseline| {
                    let scope = baseline.scope_after(state);
                    crate::mcp_serve::run_write_repairs_after_apply(state, &scope)
                });
                if let Some(ids_before) = ids_before {
                    self.register_mcp_generation(&ids_before, state);
                }
                outcome.layout_dirty |= write_repairs;
            });
        }
        let _ = ack.send(answer);
        if applied {
            if let Some(target) = roots_before
                .as_deref()
                .and_then(|before| new_page_root(before, state))
            {
                self.follow_target = Some(target);
            }
            outcome.repaint = true;
            outcome.layout_dirty |= layout_dirty;
            outcome.document_edited |= state.document_revision() != revision_before;
        }
    }

    /// Tag a JUST-APPLIED `batch_design` write's genuinely new content
    /// with canvas-generation indicators, so the radar-scan (root frame
    /// glow — `de_editor_ui`'s `canvas_generation_scan` gates purely on
    /// `AgentIndicators.frames` being non-empty) and the per-node reveal
    /// entrance animation activate for MCP-driven generation the same
    /// way they already do for the in-app design-agent loop. A no-op
    /// when nothing new landed (a `batch_design` Direct-op call that
    /// only tweaked an existing node's properties, say).
    fn register_mcp_generation(&mut self, ids_before: &HashSet<String>, state: &EditorState) {
        let now_ms = crate::design_agent_tools::reveal_now_millis();
        let mut saw_new_content = false;
        for node in state.active_children() {
            if !ids_before.contains(node.id_str()) {
                saw_new_content = true;
                break;
            }
        }
        if !saw_new_content {
            // Reveals can still land nested under an EXISTING root (an
            // "add a section to this screen" follow-up) even when no
            // top-level id is new — `register_new_node_reveals` below
            // walks the whole tree, so check that shape too before
            // giving up entirely.
            saw_new_content = state
                .active_children()
                .iter()
                .any(|node| subtree_has_new_id(node, ids_before));
        }
        if !saw_new_content {
            return;
        }
        let epoch = self.resolve_mcp_epoch(now_ms);
        let (name, color) = self
            .client_identity
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
            .unwrap_or_else(|| {
                (
                    MCP_CLIENT_FALLBACK_NAME.to_string(),
                    MCP_CLIENT_COLOR.to_string(),
                )
            });
        // Only a genuinely NEW top-level Frame is a fresh generation
        // root — mirrors `design_loop_indicator.rs::register_new_frames`
        // (Frame-only) and `run_screen_groups.rs::insert_screen_group_roots`
        // (new-vs-existing top-level diff), the two established places
        // this codebase already tags a root frame.
        for node in state.active_children() {
            if matches!(node, PenNode::Frame(_)) && !ids_before.contains(node.id_str()) {
                de_editor_core::agent_indicators::add_frame(epoch, node.id_str(), &color, &name);
            }
        }
        crate::design_agent_tools::register_new_node_reveals(
            ids_before,
            state,
            Some(epoch),
            now_ms,
        );
        self.last_mcp_epoch = epoch;
        // Each `batch_design` call is its own self-contained turn — no
        // idle-timeout bookkeeping needed. `finish_if_epoch` is the
        // established graceful-drain: `run_active` drops immediately but
        // the already-queued reveals keep animating at their own pace
        // (`agent_indicators.rs`'s paint-side maintenance retires the
        // epoch once the queue empties), so this is safe to call even
        // though the call that just landed is still visually settling.
        de_editor_core::agent_indicators::finish_if_epoch(epoch);
    }

    /// Reuse the last MCP epoch while its reveal queue is still
    /// draining (`latest_reveal_end_ms` is the same "is anything still
    /// animating" check the orchestrator's own tree-restructure gate
    /// polls), so a burst of back-to-back `batch_design` calls (a
    /// multi-screen design, one call per screen) reads as one
    /// continuous generation instead of each call clipping the
    /// previous one's tail animation via `begin()`'s "bump epoch +
    /// clear every map" semantics. Starts fresh once the queue empties.
    fn resolve_mcp_epoch(&self, now_ms: u64) -> u64 {
        if self.last_mcp_epoch != 0 {
            if let Some(end_ms) =
                de_editor_core::agent_indicators::latest_reveal_end_ms(self.last_mcp_epoch)
            {
                if now_ms < end_ms {
                    return self.last_mcp_epoch;
                }
            }
        }
        de_editor_core::agent_indicators::begin()
    }
}

/// Whether `node` or any descendant carries an id not in `ids_before` —
/// the "did ANY new content land, even nested under an existing root"
/// check `register_mcp_generation` needs before deciding whether a
/// `batch_design` call is worth animating at all.
fn subtree_has_new_id(node: &PenNode, ids_before: &HashSet<String>) -> bool {
    if !ids_before.contains(node.id_str()) {
        return true;
    }
    if let Some(children) = node.children() {
        return children
            .iter()
            .any(|child| subtree_has_new_id(child, ids_before));
    }
    false
}

fn command_invalidates_layout(cmd: &EditorCommand) -> bool {
    match cmd {
        EditorCommand::ClearSelection
        | EditorCommand::SetSelection { .. }
        | EditorCommand::SetSelectionSet { .. }
        | EditorCommand::ToggleNodeSelection { .. }
        | EditorCommand::SetViewport { .. }
        | EditorCommand::SetActiveTool { .. }
        | EditorCommand::CopySelected => false,
        EditorCommand::SetNodeFlag { flag, .. } => {
            !matches!(flag, de_editor_core::NodeFlag::Collapsed)
        }
        _ => true,
    }
}

/// Root ids per page id, in page order.
fn page_root_ids(state: &EditorState) -> Vec<(String, Vec<String>)> {
    let roots = |children: &[PenNode]| -> Vec<String> {
        children.iter().map(|n| n.id_str().to_string()).collect()
    };
    match state.doc.pages.as_ref() {
        Some(pages) if !pages.is_empty() => pages
            .iter()
            .map(|p| (p.id.clone(), roots(&p.children)))
            .collect(),
        _ => vec![(String::new(), roots(&state.doc.children))],
    }
}

/// A page root that is in `state` but not in `before`, on a page that
/// existed before (pages are matched by id, so deleting or reordering pages
/// adds nothing); the first one in paint order, which is where placement
/// puts new roots (in front). Masters a write installs on the hidden
/// `Components` page (kit components, #365) are not followed.
fn new_page_root(before: &[(String, Vec<String>)], state: &EditorState) -> Option<McpFollowTarget> {
    page_root_ids(state)
        .into_iter()
        .enumerate()
        .find_map(|(page_index, (page_id, roots))| {
            let components_page = state
                .doc
                .pages
                .as_ref()
                .and_then(|pages| pages.get(page_index))
                .is_some_and(de_editor_core::page_mutators::is_components_page);
            if components_page {
                return None;
            }
            let (_, old) = before.iter().find(|(id, _)| *id == page_id)?;
            roots
                .into_iter()
                .find(|id| !old.contains(id))
                .map(|node_id| McpFollowTarget {
                    page_index,
                    node_id,
                })
        })
}
