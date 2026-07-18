//! Build-time shader variant registry for `acacia-vfx`.
//!
//! One [`ShaderVariantSet`] per WGSL module this crate ships, with the define
//! sets the runtime requests, exported as [`SHADER_VARIANT_SETS`] so shader
//! AOT tooling can compose and validate every variant without a GPU.
//!
//! Every module here feeds the device directly (`wgpu::ShaderSource::Wgsl`);
//! none go through the runtime `ShaderVariantCache`:
//!
//! | entry | runtime call site | defines |
//! |---|---|---|
//! | [`PARTICLE_SPAWN`] | `VfxGpuPipelines::new` (`compile_kernel`, `&[]`) | none |
//! | [`PARTICLE_SIM`] | `VfxGpuPipelines::ensure_sim_variant` (per [`ParticleVariantKey`](crate::gpu::ParticleVariantKey)) | `MOD_*` subsets |
//! | [`PARTICLE_COMPACT`] | `VfxGpuPipelines::new` (`cs_main` + `cs_reset`) | none |
//! | [`BILLBOARD`] | `VfxPipelineRes` (raw source, no preprocess) | none |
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
//! [`PARTICLE_SIM_DEFINE_UNIVERSE`]. Arbitrary runtime keys are validated
//! through [`validate_dynamic_variant`] instead.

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
/// Runtime keys combine these arbitrarily; see [`validate_dynamic_variant`].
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
    let mut provider = acacia_shader::InMemorySourceProvider::new();
    for (path, source) in set.includes {
        provider.insert(*path, *source);
    }
    let output = acacia_shader::preprocess(set.root_path, set.root_source, defines, &provider)
        .map_err(|e| format!("{}: preprocess failed: {e}", set.name))?;
    acacia_shader::validate_composed_wgsl(&output.wgsl)
        .map_err(|diagnostic| output.source_map.rewrite_error(&diagnostic))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::{Curve, CurveKey, Gradient};
    use crate::effect::{InheritModeDesc, ModifierDesc};
    use crate::gpu::variant::ParticleVariantKey;
    use glam::{Vec3, Vec4};

    /// Every registered variant of every set composes and naga-validates
    /// through the shared AOT harness (imports resolve, defines gate cleanly,
    /// the composed WGSL parses and fully validates).
    #[test]
    fn every_registered_variant_validates() {
        for set in SHADER_VARIANT_SETS {
            let variants =
                acacia_shader::validate_variant_set(set).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(variants.len(), set.define_sets.len());
        }
    }

    #[test]
    fn registry_entries_are_unique() {
        let mut names: Vec<&str> = SHADER_VARIANT_SETS.iter().map(|s| s.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SHADER_VARIANT_SETS.len(), "duplicate names");

        let mut roots: Vec<&str> = SHADER_VARIANT_SETS.iter().map(|s| s.root_path).collect();
        roots.sort_unstable();
        roots.dedup();
        assert_eq!(roots.len(), SHADER_VARIANT_SETS.len(), "duplicate roots");

        for set in SHADER_VARIANT_SETS {
            let mut sets: Vec<BTreeSet<&str>> = set
                .define_sets
                .iter()
                .map(|d| d.iter().copied().collect())
                .collect();
            let before = sets.len();
            sets.sort();
            sets.dedup();
            assert_eq!(sets.len(), before, "{}: duplicate define set", set.name);
        }
    }

    /// The registered define sets mirror the runtime call sites: the fixed
    /// kernels compile with no defines; the sim kernel registers the base
    /// variant, every single-modifier variant, and the full universe.
    #[test]
    fn registered_define_sets_mirror_runtime_call_sites() {
        for set in [
            &PARTICLE_SPAWN,
            &PARTICLE_COMPACT,
            &BILLBOARD,
            &BILLBOARD_GPU,
        ] {
            assert_eq!(
                set.define_sets,
                &[&[] as &[&str]],
                "{}: compiled exactly once with no defines",
                set.name,
            );
        }

        let registered: Vec<BTreeSet<&str>> = PARTICLE_SIM
            .define_sets
            .iter()
            .map(|d| d.iter().copied().collect())
            .collect();
        assert!(registered.contains(&BTreeSet::new()), "base variant");
        for define in PARTICLE_SIM_DEFINE_UNIVERSE {
            assert!(
                registered.contains(&BTreeSet::from([*define])),
                "single-modifier variant {define} must be registered",
            );
        }
        let universe: BTreeSet<&str> = PARTICLE_SIM_DEFINE_UNIVERSE.iter().copied().collect();
        assert!(registered.contains(&universe), "all-modifiers variant");
        assert_eq!(
            registered.len(),
            2 + PARTICLE_SIM_DEFINE_UNIVERSE.len(),
            "exactly base + singletons + universe",
        );
    }

    /// [`PARTICLE_SIM_DEFINE_UNIVERSE`] stays in lockstep with
    /// [`ParticleVariantKey::from_modifiers`](crate::gpu::ParticleVariantKey::from_modifiers): an effect carrying every
    /// GPU-mapped modifier derives exactly the universe. Adding a new `MOD_*`
    /// define to the key derivation without registering it here fails this.
    #[test]
    fn define_universe_matches_variant_key_derivation() {
        let all_modifiers = vec![
            ModifierDesc::Gravity {
                acceleration: Vec3::new(0.0, -9.81, 0.0),
            },
            ModifierDesc::ForceOverLifetime {
                curve: Curve::constant(Vec3::Y),
            },
            ModifierDesc::VelocityOverLifetime {
                curve: Curve::constant(Vec3::X),
            },
            ModifierDesc::LinearDrag { drag: 0.1 },
            ModifierDesc::Noise {
                frequency: 1.0,
                amplitude: 1.0,
                octaves: 3,
                scroll_speed: 0.1,
            },
            ModifierDesc::LimitVelocity {
                max_speed: 10.0,
                damping: 0.5,
            },
            ModifierDesc::InheritVelocity {
                factor: 0.5,
                mode: InheritModeDesc::Current,
            },
            ModifierDesc::ColorOverLifetime {
                gradient: Gradient::from_keys(vec![CurveKey::new(0.0, Vec4::ONE)]),
            },
            ModifierDesc::SizeOverLifetime {
                curve: Curve::constant(1.0),
            },
            ModifierDesc::RotationOverLifetime {
                curve: Curve::constant(0.0),
            },
        ];
        let key = ParticleVariantKey::from_modifiers(&all_modifiers);
        let derived: BTreeSet<&str> = key.defines().iter().map(String::as_str).collect();
        let universe: BTreeSet<&str> = PARTICLE_SIM_DEFINE_UNIVERSE.iter().copied().collect();
        assert_eq!(derived, universe);
    }

    /// A content-driven runtime key that is NOT one of the registered
    /// structural sets still composes and validates through
    /// [`validate_dynamic_variant`] — the escape hatch for the sim kernel's
    /// 2^10 possible modifier subsets.
    #[test]
    fn dynamic_variant_key_validates_outside_registered_sets() {
        let key = ParticleVariantKey::from_modifiers(&[
            ModifierDesc::Gravity {
                acceleration: Vec3::Y,
            },
            ModifierDesc::LinearDrag { drag: 0.1 },
        ]);
        let registered: Vec<BTreeSet<&str>> = PARTICLE_SIM
            .define_sets
            .iter()
            .map(|d| d.iter().copied().collect())
            .collect();
        let as_strs: BTreeSet<&str> = key.defines().iter().map(String::as_str).collect();
        assert!(
            !registered.contains(&as_strs),
            "pair keys are intentionally not registered; they exercise the dynamic path",
        );
        validate_dynamic_variant(&PARTICLE_SIM, key.defines()).unwrap_or_else(|e| panic!("{e}"));
    }
}
