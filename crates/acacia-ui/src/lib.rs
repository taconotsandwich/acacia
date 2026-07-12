pub mod canvas;
pub mod canvas_serde;
pub mod canvas_state;
pub mod geometry_cache;
pub mod integration;
pub mod plugin;
pub mod presentation;
pub mod systems;

pub use acacia_ui_core::{css_loader, document, document_loader, dom, html_parser, transition};
pub use acacia_ui_core::{
    parse_html, parse_ui_document, CssLoader, DomNode, DomTree, ExternalStylesheet, PseudoState,
    UIDocument, UIDocumentLoader,
};
pub use canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
pub use canvas_serde::register_ui_canvas_descriptor;
pub use canvas_state::{
    UICanvasState, UiDebugHighlight, UiDocumentAssets, UiDocumentStore, UiEvent, UiEventQueue,
    UiEventType,
};
pub use integration::{ResolvedUiImage, UiImageResolveContext, UiImageResolver, UiImageResolvers};
pub use plugin::UiPlugin;
pub use presentation::{
    action_id_for_node, set_presentation_class, set_presentation_style, set_presentation_text,
    ui_action_id, UiPresentationStyleProperty,
};
pub use systems::{
    canvas_position_from_window, dispatch_ui_canvas_input, hit_test_canvas_at,
    hit_test_canvas_from_window, UiCanvasInputFrame, UiTextEditKeys,
};

#[cfg(test)]
mod tests;
