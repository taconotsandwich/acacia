//! The UI document compiler: authored markup in, compiled documents out.
//!
//! Exactly one HTML parse exists in the engine and it lives here. The compiler
//! reads a document's source, checks it against the authoring manifest the
//! build assembled, and produces the immutable
//! [`CompiledUiDocument`](acacia_ui_core::compiled::CompiledUiDocument) a
//! runtime mounts. Nothing it produces needs parsing again.
//!
//! This crate is build-time: the importer and the editor depend on it, the
//! runtime does not.

#![forbid(unsafe_code)]

pub mod compile;
pub mod descriptor;
pub mod diagnostic;
pub mod manifest;
pub mod source;

// What an element is to the engine is stated once, beside the lists that
// declare the engine's elements. It is re-exported here because a reader of a
// description reads the role off it, and the compiler is the only thing such a
// reader depends on.
pub use acacia_ui_core::{authored_element_role, UiAuthoredElementRole};
pub use compile::{
    compile_ui_document, compile_ui_source, is_authoring_identity, LOCAL_ID_ATTRIBUTE,
};
pub use descriptor::{
    describe_ui_document, UiAttributeDescription, UiAttributeRole, UiBindingDescription,
    UiComponentDescription, UiComponentParamDescription, UiComponentSlotDescription,
    UiDocumentDescription, UiElementDescription, UiPackageDescription,
};
pub use diagnostic::{UiCompileError, UiCompileErrorKind, UiCompileErrors};
pub use manifest::{assemble_authoring_manifest, AUTHORING_MANIFEST_PATH};
pub use source::{
    parse_ui_source, UiSourceDocument, UiSourceElement, UiSourceNode, UiSourceNodeKind,
    UiSourceRange,
};
