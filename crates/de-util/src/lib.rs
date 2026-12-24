//! Dependency-free leaf utilities shared across the Design Editor workspace.
//!
//! This crate exists to single-source tiny helpers that were previously
//! copy-pasted across many crates (hex-color parsing had nine divergent
//! implementations; JSON/XML escaping three and four; image-header sizing
//! lived in the editor UI). It must stay
//! dependency-free and wasm32-clean — it is in the build graph of the
//! browser host via de-editor-core / de-editor-ui.

pub mod cli_output;
pub mod display_path;
pub mod document_file;
pub mod fnv;
pub mod hex_color;
pub mod image_dimensions;
pub mod json_escape;
pub mod motion;
pub mod nesting_depth;
mod nesting_depth_error;
pub mod shader_preset;
pub mod xml_escape;

pub use image_dimensions::{
    encoded_image_dimensions, encoded_svg_intrinsic_metadata, encoded_svg_view_box_ratio,
    SvgIntrinsicMetadata, MAX_INTRINSIC_IMAGE_EDGE,
};
