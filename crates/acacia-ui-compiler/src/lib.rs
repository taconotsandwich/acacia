//! The UI document compiler: authored markup in, compiled documents out.
//!
//! Exactly one HTML parse exists in the engine and it lives here. The compiler
//! reads a document's source, checks it against the authoring manifest the
//! build assembled, and produces the immutable
//! [`CompiledUIDocument`](acacia_ui_core::compiled::CompiledUIDocument) a
//! runtime mounts. Nothing it produces needs parsing again.
//!
//! This crate is build-time: the importer and the editor depend on it, the
//! runtime does not. Compiling and describing a document sit behind the
//! `authoring` feature, because they write compiled documents; parsing source
//! and assembling the authoring manifest do not.

#![forbid(unsafe_code)]

#[cfg(any(feature = "authoring", test))]
pub mod compile;
#[cfg(any(feature = "authoring", test))]
pub mod descriptor;
pub mod diagnostic;
pub mod manifest;
pub mod source;

// What an element is to the engine, and what a binding drives on one, are
// stated once beside the lists that declare the engine's elements and the
// slots a runtime applies. They are re-exported here because a reader of a
// description reads both off it, and the compiler is the only thing such a
// reader depends on. The compiled document itself is re-exported for the same
// reason: compiling returns one, and a caller that depends on the compiler
// alone could not otherwise name what it was handed.
pub use acacia_ui_core::compiled::{
    CompiledBindingKind, CompiledBindingSurface, CompiledUIDocument, binding_attribute, binding_attributes,
    bound_property,
};
pub use acacia_ui_core::{UIAuthoredElementRole, authored_element_is_void, authored_element_role};
#[cfg(any(feature = "authoring", test))]
pub use compile::{compile_ui_document, compile_ui_source, is_authoring_identity};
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

// The crate's two entry points answer for one document: what the editor
// previews and what the import ships are the same compile. That claim is about
// the crate rather than any one module, so it is tested from the root.
#[cfg(test)]
#[path = "tests/parity/mod.rs"]
mod parity;
