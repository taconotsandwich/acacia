//! The whole route registry, core and package routes, as an editor that links
//! every package's routes sees it.

extern crate acacia_animation3d_editor;
extern crate acacia_graph_editor;

mod descriptors;
mod registry_architecture;
mod route_kinds;
// The host's answers, normalized by the editor's test support, which the
// fixture feature turns on.
#[cfg(feature = "import-worker-fixtures")]
mod route_schema;
