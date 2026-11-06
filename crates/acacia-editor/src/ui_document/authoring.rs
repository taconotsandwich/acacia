//! The authoring surface the editor edits against.
//!
//! The editor keeps no element or property table of its own. What an author
//! may write is what the assembled manifest declares, and the assembly is the
//! one `acacia-import` hands the importer, so a document the editor accepts is
//! a document the import will compile. Reading a document is the compiler's
//! source parse; accepting an edit is the compiler's compile.

use std::path::Path;
#[cfg(feature = "editor-package-acacia-ui")]
use std::sync::OnceLock;

use acacia_ui_api::UiAuthoringManifest;
use acacia_ui_compiler::source::resolve_ui_source;
use acacia_ui_compiler::{
    UiDocumentDescription, UiSourceDocument, compile_ui_source, describe_ui_source, parse_ui_source,
};

use super::UiDocumentError;

/// The authored tree `markup` describes.
///
/// The parse is the engine's only HTML parse and it never fails: a document
/// with mistakes still has an outline, so the editor can show the author what
/// they wrote while [`check`] reports what is wrong with it.
pub fn ui_source(markup: &str) -> UiSourceDocument {
    parse_ui_source(markup)
}

/// Label for markup with no file location. Such markup cannot resolve imports.
const EDITED_DOCUMENT: &str = "ui document";

/// Everything the compiler knows about `markup`: what it holds, what each
/// piece is, and what is wrong with it.
///
/// A document that does not compile is still described, so an inspector shows
/// the author what they wrote while the diagnostics say what to fix.
pub fn describe(
    path: Option<&Path>,
    markup: &str,
) -> Result<UiDocumentDescription, UiDocumentError> {
    Ok(describe_ui_source(
        &document_name(path),
        resolved_source(path, markup)?,
        authoring_manifest()?,
    ))
}

/// Accept `markup` only if the importer would compile it.
///
/// Every rewrite the editor performs is checked this way, so no edit can leave
/// a document the project cannot import.
pub fn check(path: Option<&Path>, markup: &str) -> Result<(), UiDocumentError> {
    compile_ui_source(
        &document_name(path),
        &resolved_source(path, markup)?,
        authoring_manifest()?,
    )
    .map(|_| ())
    .map_err(UiDocumentError::Compile)
}

fn document_name(path: Option<&Path>) -> std::borrow::Cow<'_, str> {
    path.map(Path::to_string_lossy)
        .unwrap_or(EDITED_DOCUMENT.into())
}

fn resolved_source(path: Option<&Path>, markup: &str) -> Result<UiSourceDocument, UiDocumentError> {
    match path {
        Some(path) => resolve_ui_source(path, markup).map_err(UiDocumentError::Compile),
        None => Ok(parse_ui_source(markup)),
    }
}

/// The manifest this editor build authors against.
///
/// It is the importer's own assembly, not a second one: `acacia-import` and
/// the editor read the same `acacia-ui-authoring` selection, so the editor
/// accepts exactly the documents the project's import accepts.
#[cfg(feature = "editor-package-acacia-ui")]
pub fn authoring_manifest() -> Result<&'static UiAuthoringManifest, UiDocumentError> {
    static MANIFEST: OnceLock<Result<UiAuthoringManifest, String>> = OnceLock::new();
    MANIFEST
        .get_or_init(|| {
            acacia_ui_authoring::ui_authoring_manifest().map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(|error| UiDocumentError::Manifest(error.clone()))
}

/// A build that selected no UI package has no UI import, so there is no
/// authoring surface and no document for the editor to accept.
///
/// The gate is exact rather than a guess: every editor feature that turns on
/// `acacia-import/acacia-ui` -- the graph and video packages included -- also
/// turns on `editor-package-acacia-ui`, so this arm compiles precisely when
/// `acacia_ui_authoring` is not a dependency. It is the absence of the
/// selection, not a second answer to it.
#[cfg(not(feature = "editor-package-acacia-ui"))]
pub fn authoring_manifest() -> Result<&'static UiAuthoringManifest, UiDocumentError> {
    Err(UiDocumentError::Manifest(
        "this editor build selected no UI package, so it imports no UI document".to_string(),
    ))
}
