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
pub mod diagnostic;
pub mod manifest;
pub mod runtime_document;
pub mod source;

pub use compile::compile_ui_document;
pub use diagnostic::{UiCompileError, UiCompileErrorKind, UiCompileErrors};
pub use manifest::{assemble_authoring_manifest, AUTHORING_MANIFEST_PATH};
pub use source::{
    parse_ui_source, UiSourceDocument, UiSourceElement, UiSourceNode, UiSourceNodeKind,
};
