use acacia_editor::viewport::ViewportPresentationSurface;
#[cfg(test)]
pub use acacia_editor_host::viewport_contract::ViewportDebugStats;

pub use acacia_editor_host::viewport_contract::{TransformValues, ViewportViewMode};

#[derive(Clone)]
pub struct ViewportPresentation {
    pub surface: ViewportPresentationSurface,
    pub image: slint::Image,
    pub overlay: slint::Image,
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[cfg_attr(test, allow(unused_imports))]
pub use acacia_editor_host::viewport::ViewportRenderer;
#[cfg(feature = "editor-package-acacia-rendering3d")]
#[cfg_attr(test, allow(unused_imports))]
pub use acacia_gizmos::GizmoTool;

#[cfg(not(feature = "editor-package-acacia-rendering3d"))]
#[cfg_attr(test, allow(unused_imports))]
pub use acacia_editor_host::viewport_base::{GizmoTool, ViewportRenderer};
