//! Manifest emission: the JSON rendering of the scripts statically linked into
//! this image.
//!
//! The child is the image a project's scripts are compiled into, so its own
//! in-graph registry already holds every `#[script]` and `#[data]` record the
//! project declares. Rendering that registry is the whole of the emission: no
//! plugin is loaded, nothing is executed beyond the record builders the derive
//! emitted, and the text written is the canonical document
//! `acacia_script_manifest::ScriptManifestJson` defines, so it is byte-identical
//! to the same manifest rendered anywhere else.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) mod editor_declarations;
pub use editor_declarations::editor_declarations_json;

use acacia_script_host::manifest_json::render_manifest_from_registry;
use acacia_script_host::registry::RegistryError;

/// Why an emission produced no document.
#[derive(Debug, thiserror::Error)]
pub enum EmitError {
    /// This image's linked-in records did not register.
    #[error("this image's script records did not register: {0}")]
    Registry(#[source] RegistryError),
    /// The registered manifest did not render as JSON.
    #[error("the manifest document did not render: {0}")]
    Render(#[source] serde_json::Error),
    /// The document's directory could not be created.
    #[error("creating the directory {} failed: {source}", .path.display())]
    Directory {
        /// The directory that could not be created.
        path: PathBuf,
        /// What the file system reported.
        #[source]
        source: io::Error,
    },
    /// The document did not reach the file system.
    #[error("writing {} failed: {source}", .path.display())]
    Write {
        /// The file that could not be written or renamed onto.
        path: PathBuf,
        /// What the file system reported.
        #[source]
        source: io::Error,
    },
}

/// Render the `#[script]` and `#[data]` types linked into this image and write
/// them to `path` as the canonical manifest document.
///
/// The text is exactly
/// [`ScriptManifestJson::to_canonical_json`](acacia_script_manifest::ScriptManifestJson::to_canonical_json),
/// with no trailing newline, so a consumer can compare the file to any other
/// rendering of the same manifest byte for byte.
///
/// The path's directory is created first, and the write is atomic: the text
/// lands in a scratch file beside the destination and is renamed onto it, so a
/// reader sees either the previous document or the whole new one, and a failure
/// leaves no half-written manifest anywhere.
pub fn emit_script_manifests(path: &Path) -> Result<(), EmitError> {
    let document = render_manifest_from_registry().map_err(EmitError::Registry)?;
    let text = document.to_canonical_json().map_err(EmitError::Render)?;
    write_document(path, &text)
}

/// Write the project image's editor declaration document atomically.
pub fn emit_editor_declarations(path: &Path) -> Result<(), EmitError> {
    let text = editor_declarations_json().map_err(EmitError::Render)?;
    write_document(path, &text)
}

/// Put `text` at `path` in one step.
fn write_document(path: &Path, text: &str) -> Result<(), EmitError> {
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent).map_err(|source| EmitError::Directory {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    acacia_paths::durable_fs::atomic_write(path, text.as_bytes()).map_err(|source| EmitError::Write {
        path: path.to_path_buf(),
        source,
    })
}
