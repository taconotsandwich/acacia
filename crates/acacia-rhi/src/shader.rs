use std::{collections::HashSet, sync::Arc};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::BackendId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShaderEntryPointId {
    namespace: u64,
    local: u64,
}

impl ShaderEntryPointId {
    #[must_use]
    pub const fn new(namespace: u64, local: u64) -> Option<Self> {
        if namespace == 0 || local == 0 {
            None
        } else {
            Some(Self { namespace, local })
        }
    }

    #[must_use]
    pub const fn namespace(self) -> u64 {
        self.namespace
    }

    #[must_use]
    pub const fn local(self) -> u64 {
        self.local
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct ArtifactFormatId(u64);

impl ArtifactFormatId {
    pub const WGPU_WGSL: Self = Self(u64::from_be_bytes(*b"WGSL\0\0\0\0"));
    pub const METAL_LIBRARY: Self = Self(u64::from_be_bytes(*b"MTLB\0\0\0\0"));
    /// A SPIR-V module, as words in the module's own little-endian byte order.
    pub const SPIR_V: Self = Self(u64::from_be_bytes(*b"SPRV\0\0\0\0"));

    #[must_use]
    pub const fn new(value: u64) -> Option<Self> {
        if value == 0 { None } else { Some(Self(value)) }
    }

    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderArtifact {
    pub backend: BackendId,
    pub format: ArtifactFormatId,
    pub payload: Arc<[u8]>,
    pub backend_abi: Arc<[u8]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderDescriptor {
    pub label: Option<String>,
    pub package_digest: [u8; 32],
    pub artifact_digest: [u8; 32],
    pub interface_digest: [u8; 32],
    pub artifact: ShaderArtifact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShaderStage {
    Vertex,
    Fragment,
    Compute,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderAbi<E = ()> {
    pub interface_digest: [u8; 32],
    pub entry_points: Vec<ShaderAbiEntry<E>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderAbiEntry<E = ()> {
    pub id: ShaderEntryPointId,
    pub stage: ShaderStage,
    pub emitted_symbol: String,
    pub extension: E,
}

pub type ShaderAbiCore = ShaderAbi<()>;

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum ShaderAbiValidationError {
    #[error("shader ABI interface digest must not be all zero")]
    ZeroInterfaceDigest,
    #[error("shader ABI must contain at least one entry point")]
    NoEntryPoints,
    #[error("shader ABI entry point ids are not strictly increasing: {previous:?} precedes {current:?}")]
    EntryPointIdsNotStrictlyIncreasing {
        previous: ShaderEntryPointId,
        current: ShaderEntryPointId,
    },
    #[error("shader ABI entry point {id:?} has an empty emitted symbol")]
    EmptyEmittedSymbol { id: ShaderEntryPointId },
    #[error("shader ABI entry point {id:?} emitted symbol contains a NUL byte")]
    EmittedSymbolContainsNul { id: ShaderEntryPointId },
    #[error("shader ABI emitted symbol {symbol:?} is duplicated")]
    DuplicateEmittedSymbol { symbol: String },
}

impl<E> ShaderAbi<E> {
    pub fn validate_common(&self) -> Result<(), ShaderAbiValidationError> {
        if self.interface_digest.iter().all(|byte| *byte == 0) {
            return Err(ShaderAbiValidationError::ZeroInterfaceDigest);
        }
        if self.entry_points.is_empty() {
            return Err(ShaderAbiValidationError::NoEntryPoints);
        }
        for entries in self.entry_points.windows(2) {
            if entries[0].id >= entries[1].id {
                return Err(ShaderAbiValidationError::EntryPointIdsNotStrictlyIncreasing {
                    previous: entries[0].id,
                    current: entries[1].id,
                });
            }
        }

        let mut emitted_symbols = HashSet::with_capacity(self.entry_points.len());
        for entry in &self.entry_points {
            if entry.emitted_symbol.is_empty() {
                return Err(ShaderAbiValidationError::EmptyEmittedSymbol { id: entry.id });
            }
            if entry.emitted_symbol.as_bytes().contains(&0) {
                return Err(ShaderAbiValidationError::EmittedSymbolContainsNul { id: entry.id });
            }
            if !emitted_symbols.insert(entry.emitted_symbol.as_str()) {
                return Err(ShaderAbiValidationError::DuplicateEmittedSymbol {
                    symbol: entry.emitted_symbol.clone(),
                });
            }
        }

        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/shader/mod.rs"]
mod tests;
