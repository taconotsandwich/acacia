#![forbid(unsafe_code)]

pub mod animation;
pub mod authoring;
pub mod compiled;
pub mod css_loader;
pub mod dom;
pub mod transition;
pub mod vector;

pub use acacia_ui_style::PseudoState;
pub use animation::{ActiveAnimations, AnimationState};
pub use authoring::{
    CORE_AUTHORING_OWNER, CORE_AUTHORING_SCHEMA_VERSION, UiAuthoredElementRole,
    authored_element_is_void, authored_element_role, core_authoring_fragment,
};
pub use compiled::{
    COMPILED_UI_DOCUMENT_SCHEMA_VERSION, CompiledBindingKind, CompiledItemSource,
    CompiledUiDocument, CompiledUiDocumentError, CompiledUiDocumentLoader, CompiledUiDocumentParts,
};
pub use css_loader::{CascadingStyleSheets, CssLoader};
pub use dom::{DomNode, DomNodeKind, DomTree};
pub use vector::{
    UI_VECTOR_IMAGE_SCHEMA_VERSION, UiVectorImage, UiVectorImageError, UiVectorImageLoader,
    UiVectorShape,
};

/// The committed manifest of how every declaration is stored in a compiled
/// document. Its text changes exactly when a stored shape does.
pub const COMPILED_UI_DECLARATIONS: &str = include_str!("../compiled/declarations.txt");

#[cfg(test)]
#[path = "tests/boundary_tests/mod.rs"]
mod boundary_tests;
