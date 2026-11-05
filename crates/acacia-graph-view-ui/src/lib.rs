//! Gameplay-visible UI projection for immutable [`acacia_graph_view`] assets.
//!
//! The crate is deliberately presentation-only. It consumes the decode-only
//! runtime asset and its transient view state, then produces an ordinary
//! in-memory Acacia UI document. It has no graph source parser, topology edit
//! commands, encoder, persistence, scripting, or FFI surface.

mod component;
mod node_descriptor;
mod projection;
mod system;

pub use component::{GraphViewUi, GraphViewUiBundle};
pub use node_descriptor::register_graph_view_descriptor;
pub use projection::{GraphViewUiProjection, project_graph_view};
pub use system::{GraphViewUiPlugin, graph_view_ui_system};

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
