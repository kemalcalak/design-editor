//! The entry points of command application, around the command match in
//! `command_apply.rs`.

use crate::{DocumentIdAllocator, EditorCommand, EditorState, IdAllocError, IdAllocator};

impl EditorState {
    /// Apply a command using the caller's document-wide id policy.
    ///
    /// Validation failures remain `Ok(false)`; allocator exhaustion is typed
    /// so the host can report it instead of minting a fallback id. A command
    /// that would nest nodes past the loader's limit is refused the same way
    /// ([`Self::nesting_refusal`] tells it apart, #464).
    pub fn apply_with_allocator(
        &mut self,
        cmd: EditorCommand,
        allocator: &mut dyn IdAllocator,
    ) -> Result<bool, IdAllocError> {
        let guard = self.nesting_guard(&cmd);
        let applied = self.apply_unguarded(cmd, allocator)?;
        let refused = applied && guard.is_some_and(|guard| self.refuse_deep_nesting(guard));
        Ok(applied && !refused)
    }

    /// Apply one command with the historical sequential document id policy.
    ///
    /// Returns `false` on validation or id exhaustion. Hosts that keep one
    /// allocator for the document call [`Self::apply_with_allocator`].
    pub fn apply(&mut self, command: EditorCommand) -> bool {
        let Ok(mut allocator) = DocumentIdAllocator::sequential_for_document(&self.doc) else {
            return false;
        };
        self.apply_with_allocator(command, &mut allocator)
            .unwrap_or(false)
    }
}
