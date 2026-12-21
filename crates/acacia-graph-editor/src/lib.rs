//! The acacia-graph package's editor. It declares the schemas of the graph
//! domains the package compiles, so the editor builds their palettes, nodes,
//! edges and new assets from the package rather than knowing any domain.

#![forbid(unsafe_code)]

mod session_id;
pub use session_id::GraphSessionId;

pub mod live;
pub use live::{
    DynamicGraphLiveAdapter, GRAPH_LIVE_ADAPTERS, GraphEdgeLiveState, GraphLiveAdapter, GraphLiveAdapterRegistry,
    GraphLiveState, GraphLiveStatus, GraphNodeLiveState,
};

pub mod preview;
pub use preview::{
    GraphNodePreviewAnswer, GraphNodePreviewPayload, GraphNodePreviewProvider, GraphNodePreviewRegistry,
    GraphNodePreviewRequest,
};

#[cfg(feature = "host")]
mod geometry;
#[cfg(feature = "host")]
pub mod graph_authoring;
#[cfg(feature = "host")]
pub mod project;
#[cfg(feature = "host")]
pub mod session;
#[cfg(feature = "host")]
pub mod snapshot;

#[cfg(feature = "host")]
mod extension_hooks;
#[cfg(feature = "host")]
pub mod frame;
#[cfg(feature = "host")]
pub mod graph_projection;
#[cfg(feature = "host")]
pub mod graph_surface;

#[cfg(feature = "inspector")]
pub mod inspector_lines;
// The Graph panel in the editor shell.
#[cfg(feature = "shell")]
mod shell;

#[cfg(feature = "host")]
mod host;
#[cfg(feature = "routes")]
pub mod routes;
#[cfg(feature = "host")]
mod shader_compile;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "routes")]
    routes::register(_registry);
    #[cfg(feature = "host")]
    host::register(_registry);
    #[cfg(feature = "host")]
    session::registration::register(_registry);
    #[cfg(feature = "host")]
    extension_hooks::register(_registry);
}

#[cfg(all(test, feature = "host"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(register);
}
