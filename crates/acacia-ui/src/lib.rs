#![forbid(unsafe_code)]

pub mod canvas;
pub mod canvas_serde;
pub mod canvas_state;
pub mod geometry_cache;
pub mod integration;
pub mod plugin;
pub mod presentation;
pub mod systems;

pub use acacia_ui_api::{UiActionId, UiActionKind, UiPropertyId};
pub use acacia_ui_compiler::runtime_document;
pub use acacia_ui_compiler::runtime_document::{
    parse_html, parse_ui_document, parse_ui_document_with_diagnostics, UIDocumentLoader,
};
pub use acacia_ui_core::{css_loader, document, dom, transition};
pub use acacia_ui_core::{
    CascadingStyleSheets, CssLoader, DomNode, DomNodeKind, DomTree, PseudoState, UIDocument,
};
pub use acacia_ui_style::longhand_id;
pub use canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
pub use canvas_serde::register_ui_canvas_descriptor;
pub use canvas_state::{
    UICanvasState, UiDebugHighlight, UiDocumentAssets, UiDocumentStore, UiEvent, UiEventQueue,
};
pub use integration::{ResolvedUiImage, UiImageResolveContext, UiImageResolver, UiImageResolvers};
pub use plugin::UiPlugin;
pub use presentation::{
    action_id_for_node, set_presentation_class, set_presentation_style, set_presentation_text,
    UiPresentationRefusal,
};
pub use systems::{canvas_position_from_window, hit_test_canvas_at, hit_test_canvas_from_window};

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
