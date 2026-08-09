//! This crate holds the frontend-neutral editor runtime.

#[cfg(feature = "editor-package-acacia-graph")]
pub mod graph_projection;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod managed_editor;
