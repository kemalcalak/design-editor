//! Standalone wrappers around command application.

use crate::{EditorCommand, EditorState, IdAllocError, IdAllocator};

impl EditorState {
    /// [`Self::apply_one`], measuring the document around it in this crate's
    /// tests. Each command checks the nesting limit where it places its
    /// nodes (#464); this is the backstop for one that forgets.
    pub(crate) fn apply_measured(
        &mut self,
        cmd: EditorCommand,
        allocator: &mut dyn IdAllocator,
    ) -> Result<bool, IdAllocError> {
        #[cfg(test)]
        let before = crate::nesting_depth::document_depth(&self.doc);
        let applied = self.apply_one(cmd, allocator);
        #[cfg(test)]
        assert!(
            crate::nesting_depth::document_depth(&self.doc)
                <= before.max(crate::nesting_depth::MAX_NODE_DEPTH),
            "a command nested the document past the limit"
        );
        applied
    }

    /// Apply one command with the historical sequential document id policy.
    ///
    /// Returns `false` on validation or id exhaustion. Hosts that keep one
    /// allocator for the document call [`Self::apply_with_allocator`].
    pub fn apply(&mut self, command: EditorCommand) -> bool {
        self.forget_nesting_refusal();
        let Ok(mut allocator) = self.document_allocator() else {
            return false;
        };
        self.apply_with_allocator(command, &mut allocator)
            .unwrap_or(false)
    }
}
