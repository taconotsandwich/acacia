//! The assembly list an `Acacia.Sdk` entry build writes to the file its
//! `AcaciaMetadataAssemblyList` property names: one absolute path per line,
//! the entry assembly and the assemblies its metadata and importers come
//! from.

use std::path::{Path, PathBuf};

/// The assemblies `list` names: canonical, sorted and without duplicates.
///
/// Blank lines are skipped. A line that names anything but an existing
/// `.dll` fails the read, and so does a list that names no assembly, since a
/// build that wrote one always names its entry assembly.
pub fn read_metadata_assembly_list(list: &Path) -> Result<Vec<PathBuf>, MetadataAssemblyListError> {
    let text = std::fs::read_to_string(list).map_err(|source| MetadataAssemblyListError::ReadList {
        list: list.to_path_buf(),
        source,
    })?;
    let mut assemblies = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let assembly = PathBuf::from(line);
        if assembly.extension().and_then(|extension| extension.to_str()) != Some("dll") {
            return Err(MetadataAssemblyListError::NonDllAssembly {
                list: list.to_path_buf(),
                assembly,
            });
        }
        let canonical = assembly
            .canonicalize()
            .map_err(|source| MetadataAssemblyListError::UnavailableAssembly {
                list: list.to_path_buf(),
                assembly: assembly.clone(),
                source,
            })?;
        assemblies.push(canonical);
    }
    assemblies.sort();
    assemblies.dedup();
    if assemblies.is_empty() {
        return Err(MetadataAssemblyListError::EmptyList {
            list: list.to_path_buf(),
        });
    }
    Ok(assemblies)
}

#[derive(Debug, thiserror::Error)]
pub enum MetadataAssemblyListError {
    #[error("managed build did not produce metadata assembly list {}: {source}", list.display())]
    ReadList {
        list: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("metadata assembly list {} contains a non-DLL path: {}", list.display(), assembly.display())]
    NonDllAssembly { list: PathBuf, assembly: PathBuf },
    #[error("metadata assembly {} from {} is unavailable: {source}", assembly.display(), list.display())]
    UnavailableAssembly {
        list: PathBuf,
        assembly: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("metadata assembly list {} names no assembly", list.display())]
    EmptyList { list: PathBuf },
}

#[cfg(test)]
#[path = "tests/metadata_assembly_list/mod.rs"]
mod tests;
