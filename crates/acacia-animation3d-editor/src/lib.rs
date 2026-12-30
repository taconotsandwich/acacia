//! The acacia-animation3d package's editor. It authors clips, sprite
//! frames, montages, motion databases, retarget maps, IK and pose masks,
//! previews them in the panels and the viewport, and serves the animation
//! routes and the Play inspection of animators, registering each with the
//! editor rather than the editor knowing animation.

#![forbid(unsafe_code)]

#[cfg(all(feature = "graph", feature = "shell"))]
mod animation;
#[cfg(all(feature = "graph", feature = "shell"))]
mod animation_inspector;
#[cfg(feature = "host")]
pub mod authoring_draft;
#[cfg(feature = "host")]
pub mod clip_preview;
#[cfg(feature = "graph")]
mod graph_live;
#[cfg(feature = "host")]
mod host;
#[cfg(all(feature = "host", feature = "graph"))]
pub mod ik_authoring;
#[cfg(feature = "runtime")]
mod imported_assets;
#[cfg(feature = "host")]
pub mod montage_authoring;
#[cfg(feature = "host")]
pub mod motion_database_authoring;
#[cfg(all(feature = "host", feature = "graph"))]
pub mod pose_layers;
#[cfg(feature = "host")]
pub mod pose_preview;
#[cfg(feature = "host")]
pub mod presentation;
#[cfg(feature = "host")]
pub mod project;
#[cfg(feature = "shell")]
mod ragdoll_inspector;
#[cfg(feature = "host")]
pub mod retarget_authoring;
#[cfg(feature = "routes")]
pub mod routes;
#[cfg(feature = "host")]
pub mod session;
// The Animation panel and the asset preview's skeleton in the editor shell.
#[cfg(feature = "shell")]
mod shell;
#[cfg(feature = "world-view")]
mod world_view;

#[cfg(all(feature = "graph", feature = "shell"))]
pub use animation::AnimationGraph3D;
#[cfg(all(feature = "graph", feature = "shell"))]
pub use animation_inspector::model::{
    AnimationInspection, AnimationInspectorError, AnimationRow, EntrySelection, PreviewState,
};

#[cfg(all(test, feature = "graph", feature = "shell"))]
#[path = "tests/animation.rs"]
mod animation_tests;

#[cfg(all(test, feature = "host"))]
#[path = "tests/project/retarget/transaction/fixture.rs"]
mod test_rig;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "runtime")]
    imported_assets::register(_registry);
    #[cfg(feature = "routes")]
    routes::register(_registry);
    #[cfg(feature = "host")]
    host::register(_registry);
    #[cfg(feature = "host")]
    presentation::registration::register(_registry);
    #[cfg(feature = "host")]
    presentation::viewport::register(_registry);
    #[cfg(feature = "host")]
    project::registration::register(_registry);
    #[cfg(feature = "host")]
    session::registration::register(_registry);
    #[cfg(feature = "world-view")]
    world_view::register(_registry);
}

#[cfg(all(test, feature = "host"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_registry| {
        register(_registry);
        #[cfg(feature = "graph")]
        acacia_graph_editor::register(_registry);
    });
}
