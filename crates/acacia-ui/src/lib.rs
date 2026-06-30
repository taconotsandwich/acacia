pub mod canvas;
pub mod canvas_serde;
pub mod canvas_state;
pub mod css_loader;
pub mod document;
pub mod document_loader;
pub mod dom;
pub mod geometry_cache;
pub mod html_parser;
pub mod integration;
pub mod plugin;
pub mod systems;
pub mod transition;

pub use acacia_ui_style::PseudoState;
pub use canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
pub use canvas_serde::register_ui_canvas_descriptor;
pub use canvas_state::{
    UICanvasState, UiDocumentAssets, UiDocumentStore, UiEvent, UiEventQueue, UiEventType,
};
pub use css_loader::{CssLoader, ExternalStylesheet};
pub use document::UIDocument;
pub use document_loader::{parse_ui_document, UIDocumentLoader};
pub use dom::{DomNode, DomTree};
pub use html_parser::parse_html;
pub use integration::{ResolvedUiImage, UiImageResolveContext, UiImageResolver, UiImageResolvers};
pub use plugin::UiPlugin;
pub use systems::{canvas_position_from_window, hit_test_canvas_at, hit_test_canvas_from_window};

#[cfg(test)]
mod tests;
