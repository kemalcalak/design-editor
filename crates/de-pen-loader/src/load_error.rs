//! Why the canonical loader refused a document.

use de_editor_core::nesting_depth::NestingDepthError;
use jian_ops_schema::OpsSchemaError;

/// A document the loader does not open.
#[derive(Debug)]
pub enum DocumentLoadError {
    /// The schema's own rejection: malformed JSON, an unsupported version,
    /// a node of the wrong shape.
    Schema(OpsSchemaError),
    /// The document nests too deep to be parsed and edited on the stacks
    /// the product runs on (#464).
    TooDeep(NestingDepthError),
}

impl std::fmt::Display for DocumentLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Schema(error) => error.fmt(f),
            Self::TooDeep(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for DocumentLoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Schema(error) => Some(error),
            Self::TooDeep(error) => Some(error),
        }
    }
}

impl From<OpsSchemaError> for DocumentLoadError {
    fn from(error: OpsSchemaError) -> Self {
        Self::Schema(error)
    }
}

impl From<serde_json::Error> for DocumentLoadError {
    fn from(error: serde_json::Error) -> Self {
        Self::Schema(error.into())
    }
}

impl From<NestingDepthError> for DocumentLoadError {
    fn from(error: NestingDepthError) -> Self {
        Self::TooDeep(error)
    }
}
