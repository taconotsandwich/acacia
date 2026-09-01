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
pub use dom::{DomNode, DomNodeKind, DomTree};
pub use html_parser::parse_html;

#[cfg(test)]
#[path = "tests/boundary_tests/mod.rs"]
mod boundary_tests;
