pub mod css_loader;
pub mod document;
pub mod document_loader;
pub mod dom;
pub mod html_parser;
pub mod transition;

pub use acacia_ui_style::PseudoState;
pub use css_loader::{CascadingStyleSheets, CssLoader};
pub use document::UIDocument;
pub use document_loader::{
    parse_ui_document, parse_ui_document_with_diagnostics, UIDocumentLoader,
};
pub use dom::{DomNode, DomTree};
pub use html_parser::parse_html;

#[cfg(test)]
mod boundary_tests {
    #[test]
    fn manifest_has_no_render_window_input_or_gpu_runtime_dependencies() {
        let manifest = include_str!("../Cargo.toml");
        for dependency in [
            "acacia-render",
            "acacia-gpu",
            "acacia-input",
            "acacia-window",
            "acacia-ui-paint",
        ] {
            assert!(
                !manifest.contains(dependency),
                "acacia-ui-core must stay neutral; found dependency marker {dependency}"
            );
        }
    }
}
