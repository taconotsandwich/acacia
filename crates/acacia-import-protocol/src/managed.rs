use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::Sha256Digest;

/// The .NET runtime and the verified assemblies a worker hosts managed
/// importers from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "ManagedImporterRuntimeFields",
    into = "ManagedImporterRuntimeFields"
)]
pub struct ManagedImporterRuntime {
    hostfxr_path: String,
    editor_assembly_dir: String,
    assemblies: Vec<ManagedImporterAssembly>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ManagedImporterRuntimeFields {
    hostfxr_path: String,
    editor_assembly_dir: String,
    assemblies: Vec<ManagedImporterAssembly>,
}

impl ManagedImporterRuntime {
    /// `editor_assembly_dir` holds `Acacia.Editor.dll` and its runtime
    /// configuration. `assemblies` are strictly sorted by path.
    pub fn new(
        hostfxr_path: impl Into<String>,
        editor_assembly_dir: impl Into<String>,
        assemblies: Vec<ManagedImporterAssembly>,
    ) -> Result<Self, ManagedImporterRuntimeError> {
        let hostfxr_path = hostfxr_path.into();
        let editor_assembly_dir = editor_assembly_dir.into();
        validate_path(&hostfxr_path)?;
        validate_path(&editor_assembly_dir)?;
        if assemblies.is_empty() {
            return Err(ManagedImporterRuntimeError::NoAssemblies);
        }
        let mut digests = BTreeSet::new();
        for assembly in &assemblies {
            if !digests.insert(assembly.sha256()) {
                return Err(ManagedImporterRuntimeError::DuplicateAssemblyDigest {
                    sha256: assembly.sha256().clone(),
                });
            }
        }
        for pair in assemblies.windows(2) {
            if pair[0].assembly_path() >= pair[1].assembly_path() {
                return Err(ManagedImporterRuntimeError::UnsortedAssemblies {
                    previous: pair[0].assembly_path().to_string(),
                    current: pair[1].assembly_path().to_string(),
                });
            }
        }
        Ok(Self {
            hostfxr_path,
            editor_assembly_dir,
            assemblies,
        })
    }

    pub fn hostfxr_path(&self) -> &str {
        &self.hostfxr_path
    }

    pub fn editor_assembly_dir(&self) -> &str {
        &self.editor_assembly_dir
    }

    pub fn assemblies(&self) -> &[ManagedImporterAssembly] {
        &self.assemblies
    }
}

impl TryFrom<ManagedImporterRuntimeFields> for ManagedImporterRuntime {
    type Error = ManagedImporterRuntimeError;

    fn try_from(fields: ManagedImporterRuntimeFields) -> Result<Self, Self::Error> {
        Self::new(
            fields.hostfxr_path,
            fields.editor_assembly_dir,
            fields.assemblies,
        )
    }
}

impl From<ManagedImporterRuntime> for ManagedImporterRuntimeFields {
    fn from(runtime: ManagedImporterRuntime) -> Self {
        Self {
            hostfxr_path: runtime.hostfxr_path,
            editor_assembly_dir: runtime.editor_assembly_dir,
            assemblies: runtime.assemblies,
        }
    }
}

/// A managed assembly whose declared importers the worker loads, pinned to
/// the digest the worker verifies before loading it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "ManagedImporterAssemblyFields",
    into = "ManagedImporterAssemblyFields"
)]
pub struct ManagedImporterAssembly {
    assembly_path: String,
    sha256: Sha256Digest,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ManagedImporterAssemblyFields {
    assembly_path: String,
    sha256: Sha256Digest,
}

impl ManagedImporterAssembly {
    pub fn new(
        assembly_path: impl Into<String>,
        sha256: Sha256Digest,
    ) -> Result<Self, ManagedImporterRuntimeError> {
        let assembly_path = assembly_path.into();
        validate_path(&assembly_path)?;
        Ok(Self {
            assembly_path,
            sha256,
        })
    }

    pub fn assembly_path(&self) -> &str {
        &self.assembly_path
    }

    pub fn sha256(&self) -> &Sha256Digest {
        &self.sha256
    }
}

impl TryFrom<ManagedImporterAssemblyFields> for ManagedImporterAssembly {
    type Error = ManagedImporterRuntimeError;

    fn try_from(fields: ManagedImporterAssemblyFields) -> Result<Self, Self::Error> {
        Self::new(fields.assembly_path, fields.sha256)
    }
}

impl From<ManagedImporterAssembly> for ManagedImporterAssemblyFields {
    fn from(assembly: ManagedImporterAssembly) -> Self {
        Self {
            assembly_path: assembly.assembly_path,
            sha256: assembly.sha256,
        }
    }
}

fn validate_path(path: &str) -> Result<(), ManagedImporterRuntimeError> {
    if path.is_empty() || path.chars().any(char::is_control) || !Path::new(path).is_absolute() {
        return Err(ManagedImporterRuntimeError::MalformedPath {
            path: path.escape_debug().to_string(),
        });
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManagedImporterRuntimeError {
    #[error("managed importer path `{path}` must be absolute and free of control characters")]
    MalformedPath { path: String },
    #[error("managed importer runtime declares no assemblies")]
    NoAssemblies,
    #[error(
        "managed importer assemblies must be strictly sorted by path; `{previous}` precedes `{current}`"
    )]
    UnsortedAssemblies { previous: String, current: String },
    #[error("managed importer assembly digest {sha256} is listed more than once")]
    DuplicateAssemblyDigest { sha256: Sha256Digest },
}

#[cfg(test)]
#[path = "tests/managed/mod.rs"]
mod tests;
