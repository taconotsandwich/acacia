use std::sync::Arc;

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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::{ArtifactFormatId, BackendId, ShaderArtifact, ShaderEntryPointId};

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
    fn entry_point_ids_require_both_identity_parts() {
        assert!(ShaderEntryPointId::new(1, 2).is_some());
        assert!(ShaderEntryPointId::new(0, 2).is_none());
        assert!(ShaderEntryPointId::new(1, 0).is_none());
    }
}
