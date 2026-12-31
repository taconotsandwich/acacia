//! Engine shader corpus aggregation for AOT composition and validation.
//!
//! Every engine crate with authored WGSL declares its full shader surface as a
//! static registry of [`ShaderVariantSet`]s. Composition roots collect those
//! registries before asking this crate to compose and naga-validate a shader
//! corpus without a GPU:
//!
//! * [`validate_registries`] — the whole-corpus build gate. Composes and
//!   validates every supplied variant of every crate, aggregating ALL failures
//!   (it does not stop at the first broken set).
//! * [`validate_wgsl_source`] — pack-time validation of a project's `.wgsl`
//!   assets, with `#import` resolution against the project's other packed
//!   shader assets and the public `@acacia/` ABI modules.
//! * [`emit_registries`] / [`write_artifact_tree`] — per-target AOT emission of
//!   the validated corpus (MSL source, SPIR-V words) and the staging
//!   primitive used only by the per-package corpus tests to lay artifacts
//!   out on disk.
//!
//! This is a build-tool library. It must never enter the shipped runtime
//! dependency graph; `tests/integration/runtime_graph.rs` pins that
//! invariant.
//!
#![forbid(unsafe_code)]

mod emit;
#[cfg(any(test, feature = "test-support"))]
pub mod package;
#[cfg(not(any(test, feature = "test-support")))]
mod package;
mod project;
mod selection;

use std::collections::BTreeSet;
use std::fmt;

use acacia_shader::{VariantValidationError, validate_variant_set};
use acacia_shader_groups::CrateRegistry;

pub use acacia_shader::ComposedVariant;
pub use emit::{
    BindingArraySize, BindingType, EmissionError, EmissionFailure, EmissionReport, EmitTarget, EmittedArtifact,
    EmittedEntryPoint, ReflectedBinding, ReflectedEntryPoint, ReflectedGroup, StorageTextureAccess, TextureSampleType,
    VariantReflection, emit_registries, write_artifact_tree,
};
pub use package::{
    BuiltProjectShader, EntryMetadata, PreparedVariant, ShaderLibraryBuildError, VariantPrepareError,
    build_player_shader_library, build_shader_library, compile_prepared_variant, compiler_fingerprint,
    metal_toolchain_fingerprint, prepare_variant, shader_asset_for_variant,
};
pub use project::{
    CAMERA_SHADER_IMPORT, LIGHTING_SHADER_IMPORT, PUBLIC_SHADER_IMPORT_PREFIX, ProjectShaderError, ProjectShaderSource,
    SPRITE_MATERIAL_SHADER_IMPORT, SURFACE_SHADER_IMPORT, UI_MATERIAL_SHADER_IMPORT, compose_project_shader,
    compose_project_shader_variant, preprocess_project_shader, project_shader_abi_digest,
    validate_surface_material_layout, validate_wgsl_source,
};
pub use selection::player_shader_registries;

/// One successfully composed and validated variant, without the composed
/// WGSL text: just enough to identify it and key caches.
#[derive(Debug, Clone)]
pub struct VariantRecord {
    pub set_name: String,
    pub defines: BTreeSet<String>,
    /// Content hash over `(composed wgsl, defines)`; matches the runtime
    /// variant cache scheme (see [`acacia_shader::content_key`]).
    pub content_key: u64,
}

/// Per-crate slice of a [`CorpusReport`].
#[derive(Debug, Clone)]
pub struct CrateCorpusReport {
    pub crate_name: &'static str,
    /// Number of [`ShaderVariantSet`]s the crate registers.
    pub set_count: usize,
    /// Total composed variants across those sets.
    pub variant_count: usize,
    /// Every composed variant, in registry order.
    pub variants: Vec<VariantRecord>,
}

/// Successful whole-corpus validation: per-crate variant counts, the total
/// composed variant count, and every variant's content key.
#[derive(Debug, Clone)]
pub struct CorpusReport {
    pub crates: Vec<CrateCorpusReport>,
    pub total_sets: usize,
    pub total_variants: usize,
}

impl fmt::Display for CorpusReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} shader variant sets, {} composed variants across {} crates",
            self.total_sets,
            self.total_variants,
            self.crates.len()
        )
    }
}

/// One variant-set failure, attributed to the crate that registers the set.
#[derive(Debug)]
pub struct CorpusFailure {
    pub crate_name: &'static str,
    pub error: VariantValidationError,
}

impl fmt::Display for CorpusFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "crate '{}': {}", self.crate_name, self.error)
    }
}

/// Aggregated whole-corpus validation failure. Carries EVERY failing set so
/// one build-gate run reports the full damage, not just the first break.
#[derive(Debug, thiserror::Error)]
pub struct CorpusError {
    pub failures: Vec<CorpusFailure>,
}

impl fmt::Display for CorpusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "engine shader corpus validation failed ({} variant set(s)):",
            self.failures.len()
        )?;
        for failure in &self.failures {
            writeln!(f, "  {failure}")?;
        }
        Ok(())
    }
}

/// Compose and validate an explicit registry list. Failures are
/// aggregated across sets and crates rather than stopping at the first one
/// (within one set, composition stops at that set's first broken variant).
pub fn validate_registries(registries: &[CrateRegistry]) -> Result<CorpusReport, CorpusError> {
    let mut crates = Vec::with_capacity(registries.len());
    let mut failures = Vec::new();
    let mut total_sets = 0;
    let mut total_variants = 0;

    for (crate_name, sets) in registries {
        let mut variants = Vec::new();
        for set in *sets {
            match validate_variant_set(set) {
                Ok(composed) => {
                    variants.extend(composed.into_iter().map(|v| VariantRecord {
                        set_name: v.set_name,
                        defines: v.defines,
                        content_key: v.content_key,
                    }));
                }
                Err(error) => failures.push(CorpusFailure { crate_name, error }),
            }
        }
        total_sets += sets.len();
        total_variants += variants.len();
        crates.push(CrateCorpusReport {
            crate_name,
            set_count: sets.len(),
            variant_count: variants.len(),
            variants,
        });
    }

    if failures.is_empty() {
        Ok(CorpusReport {
            crates,
            total_sets,
            total_variants,
        })
    } else {
        Err(CorpusError { failures })
    }
}

/// Hash `value` into `hasher` prefixed with its 64-bit little-endian byte length.
pub fn sha256_hash_field(hasher: &mut sha2::Sha256, value: &[u8]) {
    use sha2::Digest as _;
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value);
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
