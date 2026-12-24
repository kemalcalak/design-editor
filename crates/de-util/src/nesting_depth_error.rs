//! The typed failure of the document nesting limit (#464).

use crate::nesting_depth::MAX_NODE_DEPTH;

/// A document, import or write nests nodes deeper than
/// [`MAX_NODE_DEPTH`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NestingDepthError;

impl std::fmt::Display for NestingDepthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "document nests deeper than {MAX_NODE_DEPTH} levels")
    }
}

impl std::error::Error for NestingDepthError {}
