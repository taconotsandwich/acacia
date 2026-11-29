//! The acacia-graph package's editor. It declares the schemas of the graph
//! domains the package compiles, so the editor builds their palettes, nodes,
//! edges and new assets from the package rather than knowing any domain.

#![forbid(unsafe_code)]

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

#[cfg(feature = "animation3d")]
mod animation;
#[cfg(feature = "animation3d")]
mod animation_inspector;
#[cfg(feature = "behavior")]
mod behavior;
#[cfg(feature = "behavior")]
mod behavior_inspector;
#[cfg(any(feature = "animation3d", feature = "behavior"))]
mod inspector_lines;
#[cfg(feature = "schemas")]
mod shader;
// The Graph panel in the editor shell.
#[cfg(feature = "shell")]
mod shell;

#[cfg(feature = "animation3d")]
pub use animation::AnimationGraph;
#[cfg(feature = "animation3d")]
pub use animation_inspector::model::{
    AnimationInspection, AnimationRow, EntrySelection, PreviewState,
};
#[cfg(feature = "behavior")]
pub use behavior::BehaviorGraph;
#[cfg(feature = "behavior")]
pub use behavior_inspector::model::{
    BehaviorInspection, InspectorCondition, InspectorRow, RowSelection,
};
#[cfg(any(feature = "animation3d", feature = "behavior"))]
pub use inspector_lines::{InspectorLine, InspectorRoutes};
#[cfg(feature = "schemas")]
pub use shader::ShaderGraphSchema;

#[cfg(all(test, feature = "schemas"))]
#[path = "tests/shader.rs"]
mod shader_tests;

#[cfg(all(test, feature = "animation3d"))]
#[path = "tests/animation.rs"]
mod animation_tests;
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
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
