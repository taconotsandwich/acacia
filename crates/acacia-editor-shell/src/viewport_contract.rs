#[cfg(feature = "editor-package-acacia-render")]
pub use crate::viewport::{
    TransformValues, ViewportDebugStats, ViewportRenderer, ViewportViewMode,
};
#[cfg(feature = "editor-package-acacia-render")]
pub use acacia_gizmos::GizmoTool;

#[cfg(not(feature = "editor-package-acacia-render"))]
pub use crate::viewport_base::{
    GizmoTool, TransformValues, ViewportDebugStats, ViewportRenderer, ViewportViewMode,
};
