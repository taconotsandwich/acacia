//! Build-time shader variant registry for `acacia-vfx`.
//!
//! One [`ShaderVariantSet`] per authored WGSL module, with the define sets the
//! runtime may request, exported as [`SHADER_VARIANT_SETS`] so shader AOT
//! tooling can compose, validate, and compile the packages without a GPU.
//!
//! Runtime call sites resolve only immutable packages from `ShaderLibrary`:
//!
//! | entry | runtime call site | defines |
//! |---|---|---|
//! | [`PARTICLE_SPAWN`] | `VfxGpuPipelines::new` (`compile_kernel`, `&[]`) | none |
//! | [`PARTICLE_SIM`] | `VfxGpuPipelines::ensure_sim_variant` (per [`ParticleVariantKey`](crate::gpu::ParticleVariantKey)) | `MOD_*` subsets |
//! | [`PARTICLE_COMPACT`] | `VfxGpuPipelines::new` (`cs_main` + `cs_reset`) | none |
//! | [`BILLBOARD`] | `VfxPipelineRes` (baked package) | none |
//! | [`BILLBOARD_GPU`] | `VfxGpuBillboardPipeline` (`compile_kernel`, `&[]`) | none |
//!
//! ## The sim kernel's define sets are content-driven
//!
//! `particle_sim.wgsl` is the one module whose variants CANNOT be fully
//! enumerated statically: [`ParticleVariantKey::from_modifiers`](crate::gpu::ParticleVariantKey::from_modifiers) derives an
//! arbitrary subset of the ten `MOD_*` defines from each effect asset's
//! modifier list (2^10 possible sets). The registry therefore declares
//! structural coverage — the base variant, every single-modifier variant, and
//! the densest all-modifiers variant — and pins the full define universe as
//! [`PARTICLE_SIM_DEFINE_UNIVERSE`]. Exact subsets required by packed effects
//! are composed and inserted into the library during the build.

use std::collections::BTreeSet;

use acacia_shader::ShaderVariantSet;

use crate::gpu::variant::{
    MOD_COLOR_OVER_LIFETIME, MOD_DRAG, MOD_FORCE_OVER_LIFETIME, MOD_GRAVITY, MOD_INHERIT_VELOCITY,
    MOD_LIMIT_VELOCITY, MOD_NOISE, MOD_ROTATION_OVER_LIFETIME, MOD_SIZE_OVER_LIFETIME,
    MOD_VELOCITY_OVER_LIFETIME,
};
use crate::gpu::{
    PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC, PARTICLE_COMPACT_SRC, PARTICLE_SIM_SRC,
    PARTICLE_SPAWN_SRC,
};

/// The shared `#import` closure of the three compute kernels and the GPU
/// billboard shader: `particle_common.wgsl` under its canonical provider path.
const PARTICLE_INCLUDES: &[(&str, &str)] = &[(PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC)];

/// Every `MOD_*` define [`ParticleVariantKey::from_modifiers`](crate::gpu::ParticleVariantKey::from_modifiers) can emit — the
/// full universe the sim kernel's content-driven define sets are drawn from.
/// [`shader_registry::tests`](self) assert this stays in lockstep with the
/// key derivation, so a new modifier define cannot ship unregistered.
pub const PARTICLE_SIM_DEFINE_UNIVERSE: &[&str] = &[
    MOD_COLOR_OVER_LIFETIME,
    MOD_DRAG,
    MOD_FORCE_OVER_LIFETIME,
    MOD_GRAVITY,
    MOD_INHERIT_VELOCITY,
    MOD_LIMIT_VELOCITY,
    MOD_NOISE,
    MOD_ROTATION_OVER_LIFETIME,
    MOD_SIZE_OVER_LIFETIME,
    MOD_VELOCITY_OVER_LIFETIME,
];

/// Spawn kernel (`cs_main`), compiled once with no defines.
pub const PARTICLE_SPAWN: ShaderVariantSet = ShaderVariantSet {
    name: "vfx_particle_spawn",
    root_path: "vfx/particle_spawn.wgsl",
    root_source: PARTICLE_SPAWN_SRC,
    includes: PARTICLE_INCLUDES,
    define_sets: &[&[]],
};

/// Simulation uber-shader (`cs_main`), variant-keyed by `MOD_*` defines.
///
/// Registered sets are structural coverage of the content-driven universe:
/// base, each single-modifier variant, and the densest all-modifiers variant.
/// Packed content may combine these arbitrarily; the build-time content scan
/// composes and bakes each exact subset.
pub const PARTICLE_SIM: ShaderVariantSet = ShaderVariantSet {
    name: "vfx_particle_sim",
    root_path: "vfx/particle_sim.wgsl",
    root_source: PARTICLE_SIM_SRC,
    includes: PARTICLE_INCLUDES,
    define_sets: &[
        &[],
        &[MOD_COLOR_OVER_LIFETIME],
        &[MOD_DRAG],
        &[MOD_FORCE_OVER_LIFETIME],
        &[MOD_GRAVITY],
        &[MOD_INHERIT_VELOCITY],
        &[MOD_LIMIT_VELOCITY],
        &[MOD_NOISE],
        &[MOD_ROTATION_OVER_LIFETIME],
        &[MOD_SIZE_OVER_LIFETIME],
        &[MOD_VELOCITY_OVER_LIFETIME],
        PARTICLE_SIM_DEFINE_UNIVERSE,
    ],
};

/// Compaction kernel (`cs_reset` + `cs_main`), compiled once with no defines.
pub const PARTICLE_COMPACT: ShaderVariantSet = ShaderVariantSet {
    name: "vfx_particle_compact",
    root_path: "vfx/particle_compact.wgsl",
    root_source: PARTICLE_COMPACT_SRC,
    includes: PARTICLE_INCLUDES,
    define_sets: &[&[]],
};

/// CPU-instanced billboard render shader; raw static WGSL, no imports.
pub const BILLBOARD: ShaderVariantSet = ShaderVariantSet {
    name: "vfx_billboard",
    root_path: "vfx/billboard.wgsl",
    root_source: crate::render::BILLBOARD_SHADER_SRC,
    includes: &[],
    define_sets: &[&[]],
};

/// GPU-driven billboard render shader (reads the packed `Particle` struct via
/// the shared import), compiled once with no defines.
pub const BILLBOARD_GPU: ShaderVariantSet = ShaderVariantSet {
    name: "vfx_billboard_gpu",
    root_path: crate::render_gpu::BILLBOARD_GPU_PATH,
    root_source: crate::render_gpu::BILLBOARD_GPU_SHADER_SRC,
    includes: PARTICLE_INCLUDES,
    define_sets: &[&[]],
};

/// Every shader variant set this crate ships, for AOT composition/validation.
pub const SHADER_VARIANT_SETS: &[ShaderVariantSet] = &[
    PARTICLE_SPAWN,
    PARTICLE_SIM,
    PARTICLE_COMPACT,
    BILLBOARD,
    BILLBOARD_GPU,
];

/// Compose and fully validate ONE variant of `set` for an arbitrary
/// (content-driven) define set, e.g. a [`ParticleVariantKey`](crate::gpu::ParticleVariantKey) derived from an
/// effect asset's modifiers. Same preprocess + naga validation as
/// [`acacia_shader::validate_variant_set`], with diagnostics rewritten to
/// original source locations.
pub fn validate_dynamic_variant(
    set: &ShaderVariantSet,
    defines: &BTreeSet<String>,
) -> Result<(), String> {
    acacia_shader::compose_variant(set, defines)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "tests/shader_registry/mod.rs"]
mod tests;
