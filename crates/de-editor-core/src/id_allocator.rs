//! Document id allocation policies.
//!
//! The canonical schema accepts any non-empty string id. Editing keeps the
//! historical `n{counter}` convention. Callers provide the live id set so the
//! allocator runs one collision check and immediately reserves every
//! returned id.

use crate::pen_node_ext::PenNodeExt;
use crate::NodeId;
use jian_ops_schema::PenDocument;
use std::collections::HashSet;

/// Typed failure from a document id allocator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdAllocError {
    /// Advancing the allocator's `u64` counter would overflow.
    CounterExhausted,
}

impl std::fmt::Display for IdAllocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CounterExhausted => f.write_str("document id counter exhausted"),
        }
    }
}

impl std::error::Error for IdAllocError {}

/// A document id source that reserves fresh ids in the caller's live set.
pub trait IdAllocator {
    /// Allocate and reserve one id.
    ///
    /// Existing candidates are skipped. No fallback id is produced when the
    /// counter is exhausted.
    fn allocate(&mut self, taken: &mut HashSet<NodeId>) -> Result<NodeId, IdAllocError>;

    /// Whether every id this allocator hands out is above all `n{counter}`
    /// ids of the document it was made for, so none can be in use there.
    /// Only while that document is unchanged; see
    /// [`crate::EditorState::ids_to_avoid`].
    fn is_above_document(&self) -> bool {
        false
    }
}

/// Session-storable document allocator policy.
///
/// Hosts can keep one value for the lifetime of a document and pass it
/// through every allocating editor operation.
#[derive(Debug, PartialEq, Eq)]
pub enum DocumentIdAllocator {
    /// Historical standalone `n{counter}` allocation.
    Sequential(SequentialIdAllocator),
    /// [`Self::Sequential`], started above the document for one command.
    AboveDocument(SequentialIdAllocator),
}

impl DocumentIdAllocator {
    /// Build the standalone policy at an explicit counter.
    pub const fn sequential(next: u64) -> Self {
        Self::Sequential(SequentialIdAllocator::new(next))
    }

    /// Build a standalone allocator above every existing canonical id.
    pub fn sequential_for_document(doc: &PenDocument) -> Result<Self, IdAllocError> {
        Ok(Self::sequential(next_sequential_counter(doc)?))
    }

    /// Counter that will be considered by the next allocation attempt.
    pub const fn next_counter(&self) -> u64 {
        match self {
            Self::Sequential(allocator) | Self::AboveDocument(allocator) => {
                allocator.next_counter()
            }
        }
    }
}

impl IdAllocator for DocumentIdAllocator {
    fn allocate(&mut self, taken: &mut HashSet<NodeId>) -> Result<NodeId, IdAllocError> {
        match self {
            Self::Sequential(allocator) | Self::AboveDocument(allocator) => {
                allocator.allocate(taken)
            }
        }
    }

    fn is_above_document(&self) -> bool {
        matches!(self, Self::AboveDocument(_))
    }
}

/// Standalone allocator preserving Design Editor's historical `n{counter}` ids.
#[derive(Debug, PartialEq, Eq)]
pub struct SequentialIdAllocator {
    next: u64,
}

impl SequentialIdAllocator {
    /// Start from the caller-provided counter, clamping zero to legacy `n1`.
    pub const fn new(next: u64) -> Self {
        Self {
            next: if next == 0 { 1 } else { next },
        }
    }

    /// Counter that will be considered by the next allocation attempt.
    pub const fn next_counter(&self) -> u64 {
        self.next
    }

    /// Start no lower than both a caller-owned cursor and document high-water.
    pub fn for_document(doc: &PenDocument, requested_next: u64) -> Result<Self, IdAllocError> {
        Ok(Self::new(requested_next.max(next_sequential_counter(doc)?)))
    }
}

impl IdAllocator for SequentialIdAllocator {
    fn allocate(&mut self, taken: &mut HashSet<NodeId>) -> Result<NodeId, IdAllocError> {
        allocate_with(taken, &mut self.next, |counter| format!("n{counter}"))
    }
}

fn allocate_with(
    taken: &mut HashSet<NodeId>,
    next: &mut u64,
    format_id: impl Fn(u64) -> String,
) -> Result<NodeId, IdAllocError> {
    loop {
        let counter = *next;
        *next = next.checked_add(1).ok_or(IdAllocError::CounterExhausted)?;
        let candidate = NodeId::new(format_id(counter));
        if taken.insert(candidate.clone()) {
            return Ok(candidate);
        }
    }
}

/// Collect page and node ids across the complete canonical document.
///
/// Page ids and nodes share one collision domain; instance-owned content
/// ([`crate::instance_ids`]) is part of it. The walk is iterative so a
/// validated but deeply nested imported tree does not consume the call stack.
pub fn collect_document_ids(doc: &PenDocument) -> HashSet<NodeId> {
    let mut ids = HashSet::new();
    let mut stack: Vec<_> = doc.children.iter().collect();
    if let Some(pages) = doc.pages.as_ref() {
        for page in pages {
            if let Some(id) = NodeId::new_opt(page.id.as_str()) {
                ids.insert(id);
            }
            stack.extend(page.children.iter());
        }
    }
    while let Some(node) = stack.pop() {
        if let Some(id) = NodeId::new_opt(node.id_str()) {
            ids.insert(id);
        }
        crate::instance_ids::for_each_owned_id(node, &mut |id| {
            if let Some(id) = NodeId::new_opt(id) {
                ids.insert(id);
            }
        });
        if let Some(children) = node.children() {
            stack.extend(children.iter());
        }
    }
    ids
}

/// First standalone counter above every canonical `n{counter}` id (1 when
/// the document holds none).
pub fn next_sequential_counter(doc: &PenDocument) -> Result<u64, IdAllocError> {
    // Every `apply` starts here, so walk for the maximum only: collecting the
    // ids first hashed every id of the document for each command.
    let pages = doc.pages.iter().flatten();
    let page_max = pages
        .clone()
        .filter_map(|page| crate::walkers::parse_n_id(page.id.as_str()))
        .max()
        .unwrap_or(0);
    pages
        .flat_map(|page| page.children.iter())
        .chain(&doc.children)
        .map(crate::walkers::max_id_walk)
        .fold(page_max, u64::max)
        .checked_add(1)
        .ok_or(IdAllocError::CounterExhausted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{frame, rect};

    fn taken(ids: &[&str]) -> HashSet<NodeId> {
        ids.iter().copied().map(NodeId::new).collect()
    }

    #[test]
    fn id_allocator_legacy_sequence_uses_n_prefix() {
        let mut allocator = SequentialIdAllocator::new(1);
        let mut ids = HashSet::new();

        assert_eq!(allocator.allocate(&mut ids).unwrap(), NodeId::new("n1"));
        assert_eq!(allocator.allocate(&mut ids).unwrap(), NodeId::new("n2"));
        assert_eq!(allocator.next_counter(), 3);
    }

    #[test]
    fn id_allocator_legacy_zero_seed_clamps_to_one() {
        let mut allocator = SequentialIdAllocator::new(0);
        let mut ids = HashSet::new();

        assert_eq!(allocator.allocate(&mut ids).unwrap(), NodeId::new("n1"));
        assert_eq!(allocator.next_counter(), 2);
    }

    #[test]
    fn id_allocator_skips_taken_candidates() {
        let mut allocator = SequentialIdAllocator::new(1);
        let mut ids = taken(&["n1", "n2"]);

        assert_eq!(allocator.allocate(&mut ids).unwrap(), NodeId::new("n3"));
        assert!(ids.contains(&NodeId::new("n3")));
        assert_eq!(allocator.next_counter(), 4);
    }

    #[test]
    fn id_allocator_reports_counter_overflow_without_fallback() {
        let mut sequential = SequentialIdAllocator::new(u64::MAX);
        let mut ids = HashSet::new();

        assert_eq!(
            sequential.allocate(&mut ids),
            Err(IdAllocError::CounterExhausted)
        );
        assert!(ids.is_empty());
    }

    #[test]
    fn document_id_helpers_cover_pages_and_nodes() {
        let mut doc = crate::EditorState::new().doc;
        doc.pages = Some(vec![jian_ops_schema::page::PenPage {
            id: "n8".into(),
            name: "Page".into(),
            children: vec![frame(
                "frame-7",
                "Frame",
                0.0,
                0.0,
                10.0,
                10.0,
                vec![rect("n12", "Child", 0.0, 0.0, 1.0, 1.0)],
            )],
            background_color: None,
            state: None,
            lifecycle: None,
        }]);

        let ids = collect_document_ids(&doc);
        assert_eq!(ids.len(), 3);
        assert_eq!(next_sequential_counter(&doc), Ok(13));

        let mut allocator = DocumentIdAllocator::sequential_for_document(&doc).unwrap();
        let mut taken = ids;
        assert_eq!(allocator.allocate(&mut taken).unwrap(), NodeId::new("n13"));
    }

    #[test]
    fn page_creation_never_falls_back_after_sequential_exhaustion() {
        let max_id = format!("n{}", u64::MAX);
        let mut state =
            crate::test_support::state_with(vec![rect(&max_id, "Max", 0.0, 0.0, 10.0, 10.0)]);
        let before = state.doc.clone();

        assert_eq!(state.add_page(), None);
        assert_eq!(state.doc, before);
        assert!(state.doc.pages.is_none());
    }

    #[test]
    fn typed_deep_clone_reports_exhaustion_without_fabricated_id() {
        let node = rect("source", "Source", 0.0, 0.0, 10.0, 10.0);
        let mut next = u64::MAX;
        let mut taken = HashSet::new();

        assert_eq!(
            crate::walkers::try_deep_clone_with_new_ids(&node, &mut next, &mut taken),
            Err(IdAllocError::CounterExhausted)
        );
        assert!(taken.is_empty());
    }

    #[test]
    fn allocator_aware_remap_is_atomic_on_mid_subtree_exhaustion() {
        let mut nodes = vec![frame(
            "root",
            "Root",
            0.0,
            0.0,
            10.0,
            10.0,
            vec![rect("child", "Child", 0.0, 0.0, 1.0, 1.0)],
        )];
        let before = nodes.clone();
        let mut allocator = SequentialIdAllocator::new(u64::MAX - 1);
        let mut taken = HashSet::new();

        assert_eq!(
            crate::command_node::remap_subtree_ids_mapping_with_allocator(
                &mut nodes,
                &mut allocator,
                &mut taken,
            ),
            Err(IdAllocError::CounterExhausted)
        );
        assert_eq!(nodes, before);
    }

    #[test]
    fn allocator_aware_multi_paste_is_atomic_on_late_exhaustion() {
        let mut state =
            crate::test_support::state_with(vec![rect("live", "Live", 0.0, 0.0, 10.0, 10.0)]);
        state.clipboard = vec![
            rect("copy-a", "A", 0.0, 0.0, 1.0, 1.0),
            rect("copy-b", "B", 0.0, 0.0, 1.0, 1.0),
        ];
        state.set_single_selection(NodeId::new("live"));
        let before_doc = state.doc.clone();
        let before_selection = state.selection.clone();
        let mut allocator = SequentialIdAllocator::new(u64::MAX - 1);

        assert_eq!(
            state.paste_clipboard_with_allocator(&mut allocator, 10.0),
            Err(IdAllocError::CounterExhausted)
        );
        assert_eq!(state.doc, before_doc);
        assert_eq!(state.selection, before_selection);
    }

    #[test]
    fn allocator_aware_add_page_rolls_back_legacy_migration_on_late_exhaustion() {
        let mut state =
            crate::test_support::state_with(vec![rect("live", "Live", 0.0, 0.0, 10.0, 10.0)]);
        let before = state.doc.clone();
        let mut allocator = SequentialIdAllocator::new(u64::MAX - 1);

        assert_eq!(
            state.add_page_with_allocator(None, None, &mut allocator),
            Err(IdAllocError::CounterExhausted)
        );
        assert_eq!(state.doc, before);
        assert!(state.doc.pages.is_none());
    }

    #[test]
    fn legacy_group_noop_does_not_advance_the_caller_cursor() {
        let mut state =
            crate::test_support::state_with(vec![rect("n10", "Live", 0.0, 0.0, 10.0, 10.0)]);
        state.selection = crate::SelectionState {
            anchor: NodeId::new("missing"),
            set: vec![NodeId::new("missing")],
        };
        let mut next = 1;

        assert_eq!(state.group_selected(&mut next), None);
        assert_eq!(next, 1);
    }
}
