//! Engine shader corpus aggregation for AOT composition and validation.
//!
//! Every engine crate with authored WGSL declares its full shader surface as a
//! static registry of [`ShaderVariantSet`]s. This crate pulls
//! all of those registries into one place — [`ENGINE_SHADER_REGISTRIES`] —
//! so build tooling can compose and naga-validate the entire engine shader
//! corpus without a GPU:
//!
//! * [`validate_engine_corpus`] — the whole-corpus build gate. Composes and
//!   validates every registered variant of every crate, aggregating ALL
//!   failures (it does not stop at the first broken set).
//! * [`validate_wgsl_source`] — pack-time validation of a project's `.wgsl`
//!   assets, with `#import` resolution against the project's other packed
//!   shader assets and the public `@acacia/` ABI modules.
//! * [`emit_corpus`] / [`write_artifact_tree`] — per-target AOT emission of
//!   the validated corpus (MSL source, SPIR-V words) and the staging
//!   primitive used only by the per-package corpus tests to lay artifacts
//!   out on disk.
//!
//! This is a build-tool library. It must never enter the shipped runtime
//! dependency graph; `tests/integration/runtime_graph.rs` pins that
//! invariant.
//!
//! Each engine package's feature turns on the crates whose shaders that
//! package bakes, so a host compiles only its own packages' registries.

#![cfg(feature = "acacia-rendering")]
#![forbid(unsafe_code)]

mod emit;
#[cfg(feature = "acacia-rendering3d")]
mod material_instance;
#[cfg(feature = "acacia-rendering3d")]
mod material_shader;
mod package;
mod project;
mod selection;
// Share the authored registries without linking gameplay back into their
// own shader test toolchains.
#[cfg(feature = "acacia-environment3d")]
#[path = "../../acacia-environment/src/shader_registry.rs"]
mod environment_registry;
#[cfg(feature = "acacia-water")]
#[path = "../../acacia-water/src/shader_registry.rs"]
mod water_registry;

use std::collections::BTreeSet;
use std::fmt;

use acacia_shader::{ShaderVariantSet, VariantValidationError, validate_variant_set};

pub use acacia_shader::ComposedVariant;
pub use emit::{
    BindingArraySize, BindingType, EmissionError, EmissionFailure, EmissionReport, EmitTarget,
    EmittedArtifact, EmittedEntryPoint, EntryPointStage, ReflectedBinding, ReflectedEntryPoint,
    ReflectedGroup, StorageTextureAccess, TextureSampleType, TextureViewDimension,
    VariantReflection, emit_corpus, emit_registries, write_artifact_tree,
};
#[cfg(feature = "acacia-rendering3d")]
pub use material_instance::compile_material_instance_descriptor;
#[cfg(feature = "acacia-rendering3d")]
pub use material_shader::compile_material_shader_descriptor;
pub use package::{
    BuiltProjectShader, ShaderBackend, ShaderLibraryBuildError, build_engine_shader_library,
    build_player_shader_library, build_shader_library,
};
pub use project::{
    CAMERA_SHADER_IMPORT, LIGHTING_SHADER_IMPORT, PUBLIC_SHADER_IMPORT_PREFIX, ProjectShaderSource,
    SURFACE_SHADER_IMPORT, compose_project_shader, project_shader_abi_digest, validate_wgsl_source,
};
pub use selection::player_shader_registries;

/// One crate's shader registry: `(crate name, its declared variant sets)`.
pub type CrateRegistry = (&'static str, &'static [ShaderVariantSet]);

/// Every engine shader variant registry the enabled packages bake, one entry
/// per crate with authored WGSL. With every package enabled this is the
/// complete engine shader surface: all modules are compiled into the binary
/// and declared here, and packed content composes no further engine variants.
pub const ENGINE_SHADER_REGISTRIES: &[CrateRegistry] = &[
    #[cfg(feature = "acacia-environment3d")]
    ("acacia-environment", environment_registry::VARIANT_SETS),
    #[cfg(feature = "acacia-lighting2d")]
    (
        "acacia-lighting2d",
        acacia_light2d::shader_registry::VARIANT_SETS,
    ),
    #[cfg(feature = "acacia-rendering3d")]
    (
        "acacia-light3d",
        acacia_light3d::shader_registry::VARIANT_SETS,
    ),
    #[cfg(feature = "acacia-rendering3d")]
    ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
    #[cfg(feature = "acacia-rendering3d")]
    ("acacia-material", acacia_material::SHADER_VARIANT_SETS),
    #[cfg(feature = "acacia-post")]
    ("acacia-post", acacia_post::shader_registry::VARIANT_SETS),
    (
        "acacia-render",
        acacia_render::shader_registry::VARIANT_SETS,
    ),
    #[cfg(feature = "acacia-rendering2d")]
    ("acacia-render2d", acacia_render2d::RENDER2D_SHADER_VARIANTS),
    #[cfg(feature = "acacia-rendering3d")]
    (
        "acacia-render3d",
        acacia_render3d::shader_registry::VARIANT_SETS,
    ),
    #[cfg(feature = "acacia-terrain3d")]
    ("acacia-terrain3d", acacia_terrain::TERRAIN_SHADER_VARIANTS),
    #[cfg(feature = "acacia-terrain2d")]
    (
        "acacia-terrain2d",
        acacia_terrain::terrain2d::SHAPE_SHADER_VARIANTS,
    ),
    #[cfg(any(feature = "acacia-tilemap", feature = "acacia-tilemap3d"))]
    ("acacia-tilemap", acacia_tilemap::TILEMAP_SHADER_VARIANTS),
    #[cfg(feature = "acacia-ui")]
    (
        "acacia-ui-paint",
        acacia_ui_paint::shader_registry::VARIANT_SETS,
    ),
    #[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
    ("acacia-vfx", acacia_vfx::unstable::SHADER_VARIANT_SETS),
    #[cfg(feature = "acacia-water")]
    ("acacia-water", water_registry::VARIANT_SETS),
];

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
#[derive(Debug)]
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

impl std::error::Error for CorpusError {}

/// Compose and validate every registered variant of every engine crate.
///
/// This is the pack-time build gate: a failure here means an engine shader
/// that cannot compile on any device, so callers should fail the build with
/// the aggregated report.
pub fn validate_engine_corpus() -> Result<CorpusReport, CorpusError> {
    validate_registries(ENGINE_SHADER_REGISTRIES)
}

/// [`validate_engine_corpus`] over an explicit registry list. Failures are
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

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
