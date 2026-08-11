use std::{collections::HashSet, sync::Arc};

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
        if value == 0 {
            None
        } else {
            Some(Self(value))
        }
    }

    #[must_use]
    pub const fn get(self) -> u64 {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ShaderAbiValidationError {
    #[error("shader ABI interface digest must not be all zero")]
    ZeroInterfaceDigest,
    #[error("shader ABI must contain at least one entry point")]
    NoEntryPoints,
    #[error(
        "shader ABI entry point ids are not strictly increasing: {previous:?} precedes {current:?}"
    )]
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
                return Err(
                    ShaderAbiValidationError::EntryPointIdsNotStrictlyIncreasing {
                        previous: entries[0].id,
                        current: entries[1].id,
                    },
                );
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
mod tests {
    use std::{collections::BTreeSet, sync::Arc};

    use crate::{
        ArtifactFormatId, BackendId, ShaderAbi, ShaderAbiCore, ShaderAbiEntry,
        ShaderAbiValidationError, ShaderArtifact, ShaderEntryPointId, ShaderStage,
    };

    #[test]
    fn artifact_identity_is_open_and_backend_owned() {
        let custom = ArtifactFormatId::new(7).unwrap();
        let artifact = ShaderArtifact {
            backend: BackendId::WGPU,
            format: custom,
            payload: Arc::from([1]),
            backend_abi: Arc::from([2]),
        };
        assert_eq!(artifact.format.get(), 7);
    }

    #[test]
    fn declared_artifact_formats_are_distinct_and_nonzero() {
        let formats = [
            ArtifactFormatId::WGPU_WGSL,
            ArtifactFormatId::METAL_LIBRARY,
            ArtifactFormatId::SPIR_V,
        ];
        for format in formats {
            assert!(ArtifactFormatId::new(format.get()).is_some());
        }
        let distinct = formats
            .iter()
            .map(|format| format.get())
            .collect::<BTreeSet<_>>();
        assert_eq!(distinct.len(), formats.len());
    }

    #[test]
    fn entry_point_ids_require_both_identity_parts() {
        assert!(ShaderEntryPointId::new(1, 2).is_some());
        assert!(ShaderEntryPointId::new(0, 2).is_none());
        assert!(ShaderEntryPointId::new(1, 0).is_none());
    }

    #[test]
    fn shader_abi_validate_common_rejects_the_shared_failures() {
        let id = |local| ShaderEntryPointId::new(1, local).unwrap();
        let entry = |local, emitted_symbol: &str| ShaderAbiEntry {
            id: id(local),
            stage: ShaderStage::Compute,
            emitted_symbol: emitted_symbol.to_owned(),
            extension: (),
        };
        let valid = ShaderAbi {
            interface_digest: [1; 32],
            entry_points: vec![entry(1, "first"), entry(2, "second")],
        };

        assert_eq!(valid.validate_common(), Ok(()));

        let zero_digest = ShaderAbi {
            interface_digest: [0; 32],
            entry_points: valid.entry_points.clone(),
        };
        assert_eq!(
            zero_digest.validate_common(),
            Err(ShaderAbiValidationError::ZeroInterfaceDigest)
        );

        let no_entries: ShaderAbiCore = ShaderAbi {
            interface_digest: [1; 32],
            entry_points: Vec::new(),
        };
        assert_eq!(
            no_entries.validate_common(),
            Err(ShaderAbiValidationError::NoEntryPoints)
        );

        let non_increasing = ShaderAbi {
            interface_digest: [1; 32],
            entry_points: vec![entry(1, "first"), entry(1, "second")],
        };
        assert_eq!(
            non_increasing.validate_common(),
            Err(
                ShaderAbiValidationError::EntryPointIdsNotStrictlyIncreasing {
                    previous: id(1),
                    current: id(1),
                }
            )
        );

        let empty_symbol = ShaderAbi {
            interface_digest: [1; 32],
            entry_points: vec![entry(1, "")],
        };
        assert_eq!(
            empty_symbol.validate_common(),
            Err(ShaderAbiValidationError::EmptyEmittedSymbol { id: id(1) })
        );

        let nul_symbol = ShaderAbi {
            interface_digest: [1; 32],
            entry_points: vec![entry(1, "contains\0nul")],
        };
        assert_eq!(
            nul_symbol.validate_common(),
            Err(ShaderAbiValidationError::EmittedSymbolContainsNul { id: id(1) })
        );

        let duplicate_symbol = ShaderAbi {
            interface_digest: [1; 32],
            entry_points: vec![entry(1, "duplicate"), entry(2, "duplicate")],
        };
        assert_eq!(
            duplicate_symbol.validate_common(),
            Err(ShaderAbiValidationError::DuplicateEmittedSymbol {
                symbol: "duplicate".to_owned(),
            })
        );
    }
}
