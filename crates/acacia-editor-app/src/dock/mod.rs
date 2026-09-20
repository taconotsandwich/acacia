//! The editor's general window / docking framework.
//!
//! - [`model`]: the dock layout tree and its mutators (pure, unit-tested).
//! - [`solve`]: turns the tree into positioned leaf/splitter rectangles (pure).
//! - [`registry`]: the finite set of known panels and the default layout.
//!
//! - [`sinks`]: snapshot -> Slint panel props (via the `EditorBridge` global).
//! - [`bind`]: converts the core dock controller into Slint models.

pub mod bind;
pub use acacia_editor::dock::{model, registry, solve};
pub(crate) mod projection;
pub mod sinks;
