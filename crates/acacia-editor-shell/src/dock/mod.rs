//! The editor's general window / docking framework.
//!
//! - [`model`]: the dock layout tree and its mutators (pure, unit-tested).
//! - [`solve`]: turns the tree into positioned leaf/splitter rectangles (pure).
//! - [`registry`]: the finite set of known panels and the default layout.
//!
//! - [`sinks`]: snapshot -> Slint panel props (via the `EditorBridge` global).
//! - [`bind`]: the live tree state + the mutate -> solve -> push loop.

pub mod bind;
pub(super) mod min_size;
pub mod model;
pub mod persist;
pub(crate) mod projection;
pub mod registry;
pub mod sinks;
pub mod solve;
