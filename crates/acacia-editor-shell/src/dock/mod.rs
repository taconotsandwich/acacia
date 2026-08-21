//! The editor's general window / docking framework.
//!
//! - [`model`]: the dock layout tree and its mutators (pure, unit-tested).
//! - [`solve`]: turns the tree into positioned leaf/splitter rectangles (pure).
//! - [`registry`]: the finite set of known panels and the default layout.
//!
//! - [`sinks`]: snapshot -> Slint panel props (via the `EditorBridge` global).
//! - [`bind`]: the live tree state + the mutate -> solve -> push loop.

pub mod bind;
pub(super) use acacia_editor::dock::min_size;
pub use acacia_editor::dock::{model, persist, registry, solve};
pub(crate) mod projection;
pub mod sinks;
