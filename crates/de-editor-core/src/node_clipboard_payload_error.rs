//! Failures of the cross-window node clipboard payload (#445).

use std::fmt;

use crate::id_allocator::IdAllocError;

/// Why a node payload could not be written, read or pasted.
#[derive(Debug)]
pub enum NodePayloadError {
    /// There are no copied nodes to write.
    NothingCopied,
    /// The payload would exceed the size cap; the copy stays in-process
    /// (a `v1` marker is written instead).
    TooLarge { bytes: usize, cap: usize },
    /// The nodes could not be serialized.
    Encode(serde_json::Error),
    /// The `data-nodes` attribute is not valid base64.
    Base64(base64::DecodeError),
    /// The base64 payload is not a node clipboard document.
    Decode(serde_json::Error),
    /// A component master the nodes need uses an id the document already
    /// holds for something else; pasting it would duplicate ids.
    IdCollision { id: String },
    /// Minting ids for the paste failed.
    IdAlloc(IdAllocError),
}

impl fmt::Display for NodePayloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NothingCopied => write!(f, "no nodes are copied"),
            Self::TooLarge { bytes, cap } => {
                write!(
                    f,
                    "node payload of {bytes} bytes exceeds the {cap} byte cap"
                )
            }
            Self::Encode(error) => write!(f, "node payload could not be serialized: {error}"),
            Self::Base64(error) => write!(f, "node payload is not valid base64: {error}"),
            Self::Decode(error) => write!(f, "node payload is not a node document: {error}"),
            Self::IdCollision { id } => {
                write!(
                    f,
                    "component master id `{id}` is already used by another node"
                )
            }
            Self::IdAlloc(error) => write!(f, "node ids could not be minted: {error:?}"),
        }
    }
}

impl std::error::Error for NodePayloadError {}

impl From<IdAllocError> for NodePayloadError {
    fn from(error: IdAllocError) -> Self {
        Self::IdAlloc(error)
    }
}
