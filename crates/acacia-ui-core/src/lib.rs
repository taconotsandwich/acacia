pub mod animation;
pub mod authoring;
pub mod compiled;
pub mod css_loader;
pub mod document;
pub mod dom;
pub mod transition;

pub use acacia_ui_style::PseudoState;
pub use animation::{ActiveAnimations, AnimationState};
pub use authoring::{
    authored_element_is_void, authored_element_role, core_authoring_fragment,
    UiAuthoredElementRole, CORE_AUTHORING_OWNER, CORE_AUTHORING_SCHEMA_VERSION,
};
pub use compiled::{
    CompiledBindingKind, CompiledBindingTarget, CompiledItemSource, CompiledUiDocument,
    CompiledUiDocumentError, CompiledUiDocumentParts, COMPILED_UI_DOCUMENT_SCHEMA_VERSION,
};
pub use css_loader::{CascadingStyleSheets, CssLoader};
pub use document::{
    UIDocument, UIDocumentLoader, UiBinding, UiBindingSlot, UiCollectionField, UiCollectionView,
    UiDocumentPackage, UiItemBinding, UiItemTemplate, UiTextSlot,
};
pub use dom::{DomNode, DomNodeKind, DomTree};

#[cfg(test)]
#[path = "tests/boundary_tests/mod.rs"]
mod boundary_tests;
