//! The engine passes project surface shaders compose with, and which project
//! shaders the material shaders declare as surfaces.

use std::collections::HashMap;
use std::fmt;

use acacia_core::AssetId;
use acacia_render::material::{MaterialShaderDescriptor, MaterialShaderRender, MaterialShaderRenderDescriptor};
use acacia_shader::{ShaderVariantSet, SurfaceShaderContract, VariantKey};
use acacia_shader_aot::{project_shader_abi_digest, sha256_hash_field};
use sha2::{Digest, Sha256};

/// The contracts of PBR and unlit project surfaces.
///
/// The caller supplies them, because the engine package that owns the passes
/// is one a project may leave out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceShaderContracts {
    pub pbr: SurfaceShaderContract,
    pub unlit: SurfaceShaderContract,
}

impl SurfaceShaderContracts {
    /// Digest of everything a surface's compiled output takes from the engine.
    pub(crate) fn digest(&self) -> [u8; 32] {
        let mut hasher = Sha256::new();
        sha256_hash_field(&mut hasher, b"acacia-surface-contracts");
        sha256_hash_field(&mut hasher, &contract_digest(&self.pbr));
        sha256_hash_field(&mut hasher, &contract_digest(&self.unlit));
        hasher.finalize().into()
    }
}

/// Why a project shader that a material declares as a surface has no contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SurfaceProviderError {
    ConflictingKinds { shader: AssetId },
    EnginePackageMissing { shader: AssetId },
}

impl fmt::Display for SurfaceProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConflictingKinds { shader } => write!(f, "WGSL asset {shader} is declared as both PBR and unlit"),
            Self::EnginePackageMissing { shader } => write!(
                f,
                "surface material using WGSL asset {shader} requires the 'acacia-rendering3d' engine package"
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SurfaceKind {
    Pbr,
    Unlit,
}

/// The project shaders that material shaders declare as surfaces.
pub(crate) struct SurfaceProviders {
    /// `None` when the materials disagree on the kind.
    kinds: HashMap<AssetId, Option<SurfaceKind>>,
    contracts: Option<SurfaceShaderContracts>,
}

impl SurfaceProviders {
    pub(crate) fn declared_by<'a>(
        descriptors: impl IntoIterator<Item = &'a MaterialShaderDescriptor>,
        contracts: Option<SurfaceShaderContracts>,
    ) -> Self {
        let mut kinds = HashMap::new();
        for descriptor in descriptors {
            let kind = match &descriptor.render {
                MaterialShaderRenderDescriptor::Pbr { .. } => SurfaceKind::Pbr,
                MaterialShaderRenderDescriptor::Unlit => SurfaceKind::Unlit,
                MaterialShaderRenderDescriptor::Passes { .. } => continue,
            };
            kinds
                .entry(descriptor.shader.id())
                .and_modify(|declared| {
                    if *declared != Some(kind) {
                        *declared = None;
                    }
                })
                .or_insert(Some(kind));
        }
        Self { kinds, contracts }
    }

    /// The contract `shader` composes with, or `None` when no material
    /// declares it as a surface.
    pub(crate) fn contract(&self, shader: AssetId) -> Result<Option<SurfaceShaderContract>, SurfaceProviderError> {
        let Some(kind) = self.kinds.get(&shader) else {
            return Ok(None);
        };
        let kind = kind.ok_or(SurfaceProviderError::ConflictingKinds { shader })?;
        let contracts = self
            .contracts
            .ok_or(SurfaceProviderError::EnginePackageMissing { shader })?;
        Ok(Some(match kind {
            SurfaceKind::Pbr => contracts.pbr,
            SurfaceKind::Unlit => contracts.unlit,
        }))
    }
}

/// Digest of a project shader over the composed WGSL of all its variants.
///
/// A surface's digest also covers its contract, so that anything stored under
/// it was checked against that contract with every variant at hand.
pub(crate) fn program_digest(surface: Option<&SurfaceShaderContract>, variants: &[(VariantKey, [u8; 32])]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, b"acacia-project-shader-program");
    sha256_hash_field(&mut hasher, &surface.map_or([0; 32], contract_digest));
    for (key, wgsl_sha256) in variants {
        sha256_hash_field(&mut hasher, &(key.defines.len() as u64).to_le_bytes());
        for define in &key.defines {
            sha256_hash_field(&mut hasher, define.as_bytes());
        }
        sha256_hash_field(&mut hasher, wgsl_sha256);
    }
    hasher.finalize().into()
}

/// Digest of the shader ABI a material shader compiles against: the public
/// modules and, for a surface, the engine passes it composes with.
pub(crate) fn material_abi_digest(surface: Option<&SurfaceShaderContract>) -> [u8; 32] {
    let public = project_shader_abi_digest();
    let Some(contract) = surface else {
        return public;
    };
    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, b"acacia-surface-material-abi");
    sha256_hash_field(&mut hasher, &public);
    sha256_hash_field(&mut hasher, &contract_digest(contract));
    hasher.finalize().into()
}

/// The [`material_abi_digest`] a compiled material needs under `contracts`, or
/// `None` when it is a surface and there are none.
pub(crate) fn compiled_abi_digest(
    render: &MaterialShaderRender,
    contracts: Option<&SurfaceShaderContracts>,
) -> Option<[u8; 32]> {
    match render {
        MaterialShaderRender::Passes { .. } => Some(material_abi_digest(None)),
        MaterialShaderRender::Pbr { .. } => contracts.map(|contracts| material_abi_digest(Some(&contracts.pbr))),
        MaterialShaderRender::Unlit { .. } => contracts.map(|contracts| material_abi_digest(Some(&contracts.unlit))),
    }
}

fn contract_digest(contract: &SurfaceShaderContract) -> [u8; 32] {
    let SurfaceShaderContract {
        trusted,
        root_imports,
        pass_import,
        define_sets,
        reserved_variants,
    } = contract;
    let ShaderVariantSet {
        name,
        root_path,
        root_source,
        includes,
        define_sets: trusted_define_sets,
    } = trusted;
    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, b"acacia-surface-contract");
    for text in [name, root_path, root_source, pass_import] {
        sha256_hash_field(&mut hasher, text.as_bytes());
    }
    hash_count(&mut hasher, includes.len());
    for (path, source) in *includes {
        sha256_hash_field(&mut hasher, path.as_bytes());
        sha256_hash_field(&mut hasher, source.as_bytes());
    }
    hash_texts(&mut hasher, root_imports);
    hash_define_sets(&mut hasher, trusted_define_sets);
    hash_define_sets(&mut hasher, define_sets);
    hash_count(&mut hasher, reserved_variants.len());
    for reserved in *reserved_variants {
        hash_define_sets(&mut hasher, reserved.define_sets);
    }
    hasher.finalize().into()
}

fn hash_define_sets(hasher: &mut Sha256, define_sets: &[&[&str]]) {
    hash_count(hasher, define_sets.len());
    for defines in define_sets {
        hash_texts(hasher, defines);
    }
}

fn hash_texts(hasher: &mut Sha256, texts: &[&str]) {
    hash_count(hasher, texts.len());
    for text in texts {
        sha256_hash_field(hasher, text.as_bytes());
    }
}

fn hash_count(hasher: &mut Sha256, count: usize) {
    sha256_hash_field(hasher, &(count as u64).to_le_bytes());
}
