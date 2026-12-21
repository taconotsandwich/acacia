#![forbid(unsafe_code)]

pub mod authoring;
pub mod css_loader;
pub mod dom;
pub mod engine;
pub mod node_document;
pub mod vector;

pub use acacia_ui_style::PseudoState;
pub use authoring::{
    BIND_STYLE_ATTRIBUTE, CORE_AUTHORING_OWNER, CORE_AUTHORING_SCHEMA_VERSION, UIAuthoredElementRole,
    authored_element_is_void, authored_element_role, core_authoring_fragment, is_known_core_element,
};
pub use css_loader::{CascadingStyleSheets, CssLoader};
pub use dom::{DomNode, DomNodeKind, DomTree};
pub use node_document::{
    UI_DOCUMENT_COMPONENT, UI_ELEMENT_COMPONENT, UI_NODE_NAMESPACE, UI_TEMPLATE_COMPONENT, UI_TEXT_COMPONENT,
    UIBindingKind, UIBindingTarget, UIItemSource, UINodeDocument, UINodeDocumentError, is_ui_node_file,
};
pub use vector::{
    UI_VECTOR_IMAGE_SCHEMA_VERSION, UIVectorImage, UIVectorImageError, UIVectorImageLoader, UIVectorShape,
};

pub mod script;
