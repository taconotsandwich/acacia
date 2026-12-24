//! The managed importer runtime a coordinator hands its worker, built from
//! the files a script build left: the .NET host, the folder that holds
//! `Acacia.Editor.dll` and every importer assembly pinned to its digest.

use std::path::{Path, PathBuf};

use acacia_asset::hash_file;
use acacia_import_protocol::{ManagedImporterAssembly, ManagedImporterRuntime, ManagedImporterRuntimeError};

/// The runtime that hosts the importers of `assemblies` through
/// `hostfxr_path` and the `Acacia.Editor.dll` in `editor_assembly_dir`.
///
/// `assemblies` are the canonical paths a script build's assembly list
/// names. Each is pinned to the SHA-256 of its bytes as they are now, so the
/// worker refuses one that changes before it loads.
pub fn pin_managed_importers(
    hostfxr_path: &Path,
    editor_assembly_dir: &Path,
    assemblies: &[PathBuf],
) -> Result<ManagedImporterRuntime, ManagedImporterPinError> {
    let mut pinned = assemblies
        .iter()
        .map(|assembly| {
            let sha256 = hash_file(assembly).map_err(|source| ManagedImporterPinError::HashAssembly {
                assembly: assembly.clone(),
                source,
            })?;
            ManagedImporterAssembly::new(utf8(assembly)?, sha256).map_err(ManagedImporterPinError::InvalidRuntime)
        })
        .collect::<Result<Vec<_>, _>>()?;
    pinned.sort_by(|left, right| left.assembly_path().cmp(right.assembly_path()));
    let canonical_editor_dir = editor_assembly_dir.canonicalize().map_err(|source| {
        ManagedImporterPinError::CanonicalizeEditorAssemblyDir {
            path: editor_assembly_dir.to_path_buf(),
            source,
        }
    })?;
    ManagedImporterRuntime::new(utf8(hostfxr_path)?, utf8(&canonical_editor_dir)?, pinned)
        .map_err(ManagedImporterPinError::InvalidRuntime)
}

fn utf8(path: &Path) -> Result<&str, ManagedImporterPinError> {
    path.to_str().ok_or_else(|| ManagedImporterPinError::NonUtf8Path {
        path: path.to_path_buf(),
    })
}

#[derive(Debug, thiserror::Error)]
pub enum ManagedImporterPinError {
    #[error("managed importer path {} is not UTF-8", path.display())]
    NonUtf8Path { path: PathBuf },
    #[error("hash managed importer assembly {}: {source}", assembly.display())]
    HashAssembly {
        assembly: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("resolve editor assembly folder {}: {source}", path.display())]
    CanonicalizeEditorAssemblyDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    InvalidRuntime(ManagedImporterRuntimeError),
}

#[cfg(test)]
#[path = "tests/managed_importer_pin/mod.rs"]
mod tests;
