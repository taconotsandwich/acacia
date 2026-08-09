//! This crate holds the frontend-neutral editor runtime.

#[cfg(feature = "editor-package-acacia-graph")]
pub mod graph_projection;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod managed_editor;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-rendering3d"
))]
pub mod viewport;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    not(feature = "editor-package-acacia-rendering3d")
))]
pub mod viewport_base;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod viewport_contract;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-rendering3d"
))]
pub mod viewport_world;
