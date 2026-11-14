//! A plugin library the project ships already built, checked before the engine
//! uses it: one image, built for the target it is listed under, exporting the
//! entry the loader will look for.
//!
//! The loader names a plugin's entry after its file, so one name, the plugin's
//! library name, decides both: `libfastnoise.dylib` must export
//! `acacia_plugin_entry_fastnoise`.

use std::path::{Path, PathBuf};

use object::{Architecture, BinaryFormat, FileKind, NameOrOrdinal, Object};

use crate::PLUGIN_ENTRY_PREFIX;

#[derive(Debug, thiserror::Error)]
pub enum PrebuiltLibraryError {
    #[error("failed to read native plugin library {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid native plugin library {path}: {reason}")]
    InvalidImage { path: PathBuf, reason: String },
    #[error(
        "native plugin library {path} is a universal binary; list one single-architecture library per target, such as one made with `lipo -thin`"
    )]
    Universal { path: PathBuf },
    #[error(
        "native plugin library {path} is a {found} image, but {target} loads {expected} libraries"
    )]
    FormatMismatch {
        path: PathBuf,
        target: String,
        expected: String,
        found: String,
    },
    #[error("native plugin library {path} is built for {found}, not for {target}")]
    ArchitectureMismatch {
        path: PathBuf,
        target: String,
        found: String,
    },
    #[error("native plugin library {path} does not export its entry {entry}")]
    MissingEntry { path: PathBuf, entry: String },
    #[error("target {target} cannot load native plugin libraries")]
    UnsupportedTarget { target: String },
}

/// The file name a library for `target` must have to load as `library`, as
/// Cargo would name that library's cdylib. `None` for a target that does not
/// load shared libraries.
pub fn prebuilt_library_file_name(library: &str, target: &str) -> Option<String> {
    let library = library.replace('-', "_");
    Some(match target_format(target)? {
        BinaryFormat::MachO => format!("lib{library}.dylib"),
        BinaryFormat::Pe => format!("{library}.dll"),
        _ => format!("lib{library}.so"),
    })
}

/// Checks that `path` holds one library image built for `target`, a Rust target
/// triple, and that it exports the entry of `library`.
pub fn validate_prebuilt_library(
    path: &Path,
    target: &str,
    library: &str,
) -> Result<(), PrebuiltLibraryError> {
    let unsupported = || PrebuiltLibraryError::UnsupportedTarget {
        target: target.to_owned(),
    };
    let format = target_format(target).ok_or_else(unsupported)?;
    let architecture = target_architecture(target).ok_or_else(unsupported)?;
    let bytes = std::fs::read(path).map_err(|source| PrebuiltLibraryError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let invalid = |error: object::Error| PrebuiltLibraryError::InvalidImage {
        path: path.to_path_buf(),
        reason: error.to_string(),
    };
    if matches!(
        FileKind::parse(bytes.as_slice()).map_err(invalid)?,
        FileKind::MachOFat32 | FileKind::MachOFat64
    ) {
        return Err(PrebuiltLibraryError::Universal {
            path: path.to_path_buf(),
        });
    }
    let file = object::File::parse(bytes.as_slice()).map_err(invalid)?;
    if file.format() != format {
        return Err(PrebuiltLibraryError::FormatMismatch {
            path: path.to_path_buf(),
            target: target.to_owned(),
            expected: format!("{format:?}"),
            found: format!("{:?}", file.format()),
        });
    }
    if file.architecture() != architecture {
        return Err(PrebuiltLibraryError::ArchitectureMismatch {
            path: path.to_path_buf(),
            target: target.to_owned(),
            found: format!("{:?}", file.architecture()),
        });
    }
    let entry = format!("{PLUGIN_ENTRY_PREFIX}{}", library.replace('-', "_"));
    for export in file.exports().map_err(invalid)? {
        let export = export.map_err(invalid)?;
        // The loader finds the entry by name, so an export by ordinal alone is
        // not it.
        let NameOrOrdinal::Name(name) = export.name() else {
            continue;
        };
        // Mach-O symbol names carry the C compiler's leading underscore.
        let name = match format {
            BinaryFormat::MachO => name.strip_prefix(b"_").unwrap_or(name),
            _ => name,
        };
        if name == entry.as_bytes() {
            return Ok(());
        }
    }
    Err(PrebuiltLibraryError::MissingEntry {
        path: path.to_path_buf(),
        entry,
    })
}

/// The image format a target loads plugins from. iOS links its plugins into
/// the app, so it loads none.
fn target_format(target: &str) -> Option<BinaryFormat> {
    if target.contains("-apple-darwin") {
        Some(BinaryFormat::MachO)
    } else if target.contains("-windows") {
        Some(BinaryFormat::Pe)
    } else if target.contains("-linux") {
        Some(BinaryFormat::Elf)
    } else {
        None
    }
}

fn target_architecture(target: &str) -> Option<Architecture> {
    match target.split('-').next()? {
        "aarch64" => Some(Architecture::Aarch64),
        "x86_64" => Some(Architecture::X86_64),
        "i586" | "i686" => Some(Architecture::I386),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/prebuilt_library.rs"]
mod tests;
