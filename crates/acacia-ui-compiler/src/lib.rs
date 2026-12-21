//! The UI document compiler: authored markup in, `NodeAsset` documents out.
//!
//! Exactly one HTML parse exists in the engine and it lives here. The compiler
//! reads a document's source, checks it against the authoring manifest the
//! build assembled, and produces a standard `acacia_node::NodeAsset` carrying
//! the UI element/text hierarchy, document-root inline stylesheet data, and
//! `<acacia-component>` node-instance provenance.
//!
//! This crate is tooling-only: the importer and the editor depend on it; the
//! game runtime does not.

#![forbid(unsafe_code)]

#[cfg(any(feature = "authoring", test))]
pub mod compile;
#[cfg(any(feature = "authoring", test))]
pub mod descriptor;
pub mod diagnostic;
pub mod manifest;
pub mod source;

pub use acacia_node::NodeAsset;
pub use acacia_ui_core::node_document::{
    UIBindingKind, UIBindingSurface, UINodeDocument, binding_attribute, binding_attributes, bound_property,
};
pub use acacia_ui_core::{UIAuthoredElementRole, authored_element_is_void, authored_element_role};
#[cfg(any(feature = "authoring", test))]
pub use compile::{
    compile_ui_document, compile_ui_node_document, compile_ui_source, compile_ui_source_document, is_authoring_identity,
};
#[cfg(any(feature = "authoring", test))]
pub use descriptor::{
    UIAttributeDescription, UIAttributeRole, UIBindingDescription, UIBindingTargetDescription, UIComponentDescription,
    UIComponentParamDescription, UIComponentSlotDescription, UIDocumentDescription, UIElementDescription,
    UIPackageDescription, describe_ui_document, describe_ui_source,
};
pub use diagnostic::{UICompileError, UICompileErrorKind, UICompileErrors};
pub use manifest::{AUTHORING_MANIFEST_PATH, assemble_authoring_manifest};
pub use source::{
    LOCAL_ID_ATTRIBUTE, UISourceDocument, UISourceElement, UISourceNode, UISourceNodeKind, UISourceRange,
    parse_ui_source,
};

#[cfg(test)]
#[path = "tests/parity/mod.rs"]
mod parity;
