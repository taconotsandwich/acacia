#![forbid(unsafe_code)]

pub mod authoring;
pub mod compiled;
pub mod css_loader;
pub mod dom;
pub mod vector;

pub use acacia_ui_style::PseudoState;
pub use authoring::{
    BIND_STYLE_ATTRIBUTE, CORE_AUTHORING_OWNER, CORE_AUTHORING_SCHEMA_VERSION, UIAuthoredElementRole,
    authored_element_is_void, authored_element_role, core_authoring_fragment,
};
pub use compiled::{
    COMPILED_UI_DOCUMENT_SCHEMA_VERSION, CompiledBindingKind, CompiledBindingTarget, CompiledItemSource,
    CompiledUIDocument, CompiledUIDocumentError, CompiledUIDocumentLoader, CompiledUIDocumentParts,
};
pub use css_loader::{CascadingStyleSheets, CssLoader};
pub use dom::{DomNode, DomNodeKind, DomTree};
pub use vector::{
    UI_VECTOR_IMAGE_SCHEMA_VERSION, UIVectorImage, UIVectorImageError, UIVectorImageLoader, UIVectorShape,
};

/// The committed manifest of how every declaration is stored in a compiled
/// document. Its text changes exactly when a stored shape does.
pub const COMPILED_UI_DECLARATIONS: &str = include_str!("../compiled/declarations.txt");

pub mod script;

#[cfg(test)]
#[path = "tests/boundary_tests/mod.rs"]
mod boundary_tests;
