//! Font asset registry, lazy loading, and script fallbacks.
//!
//! Separates font binaries, checksums, and licensing from application code.
//! Loads the primary UI font at initialization and script fallbacks on demand.

pub mod manifest;
pub mod registry;

pub use manifest::{FontAssetMeta, FontDefaults, FontManifest};
pub use registry::{FontRegistry, SharedFontBytes};
