use acacia_editor::viewport::ViewportPresentationSurface;
#[cfg(test)]
pub use acacia_editor_host::viewport_contract::ViewportDebugStats;

pub use acacia_editor_host::viewport_contract::ViewportViewMode;

#[derive(Clone)]
pub struct ViewportPresentation {
    pub surface: ViewportPresentationSurface,
    pub image: slint::Image,
    pub overlay: slint::Image,
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[cfg_attr(test, allow(unused_imports))]
pub use acacia_editor_host::viewport::ViewportRenderer;

#[cfg(not(feature = "editor-package-acacia-rendering3d"))]
#[cfg_attr(test, allow(unused_imports))]
pub use acacia_editor_host::viewport_base::ViewportRenderer;
