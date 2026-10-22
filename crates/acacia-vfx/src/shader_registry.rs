//! Build-time shader variant registry for `acacia-vfx`.
//!
//! One [`ShaderVariantSet`] per authored WGSL module, exported as
//! [`SHADER_VARIANT_SETS`] so shader AOT tooling can compose, validate, and
//! compile the packages without a GPU.
//!
//! Particle programs compile once without defines: the GPU kernels interpret
//! each effect's encoded program at runtime, so packed content adds no variants.
//! Output depth selects a copy or clear variant according to scene depth.
//!
//! | entry | runtime call site |
//! |---|---|
//! | [`PARTICLE_SPAWN`], [`PARTICLE_SIM`], [`PARTICLE_COMPACT`], [`PARTICLE_EVENTS`], [`PARTICLE_SORT`], [`PARTICLE_COLLISION`] | the GPU executor's compute pipelines |
//! | [`DRAW_GPU`] | the GPU draw pipelines of the particle pass |
//! | [`BILLBOARD`] | the CPU instance pipelines of the particle pass |

use acacia_shader::ShaderVariantSet;

use crate::gpu::{
    DRAW_GPU_SRC, PARTICLE_COLLISION_SRC, PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC,
    PARTICLE_COMPACT_SRC, PARTICLE_EVENTS_SRC, PARTICLE_SHAPE_PATH, PARTICLE_SHAPE_SRC,
    PARTICLE_SIM_SRC, PARTICLE_SORT_SRC, PARTICLE_SPAWN_SRC, PARTICLE_VALUES_PATH,
    PARTICLE_VALUES_SRC,
};

/// The shared definitions only.
const COMMON: &[(&str, &str)] = &[(PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC)];

/// The shared definitions and value evaluation.
const COMMON_VALUES: &[(&str, &str)] = &[
    (PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC),
    (PARTICLE_VALUES_PATH, PARTICLE_VALUES_SRC),
];

/// The shared definitions, value evaluation and shape sampling.
const COMMON_VALUES_SHAPE: &[(&str, &str)] = &[
    (PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC),
    (PARTICLE_VALUES_PATH, PARTICLE_VALUES_SRC),
    (PARTICLE_SHAPE_PATH, PARTICLE_SHAPE_SRC),
];

/// A module compiled once with no defines.
const fn single(
    name: &'static str,
    root_path: &'static str,
    root_source: &'static str,
    includes: &'static [(&'static str, &'static str)],
) -> ShaderVariantSet {
    ShaderVariantSet {
        name,
        root_path,
        root_source,
        includes,
        define_sets: &[&[]],
    }
}

/// Spawn kernels (`cs_main`, `cs_commit`).
pub const PARTICLE_SPAWN: ShaderVariantSet = single(
    "vfx_particle_spawn",
    "vfx/particle_spawn.wgsl",
    PARTICLE_SPAWN_SRC,
    COMMON_VALUES_SHAPE,
);

/// Simulation kernel (`cs_main`).
pub const PARTICLE_SIM: ShaderVariantSet = single(
    "vfx_particle_sim",
    "vfx/particle_sim.wgsl",
    PARTICLE_SIM_SRC,
    COMMON_VALUES,
);

/// Compaction kernels (`cs_reset`, `cs_main`, `cs_clear`).
pub const PARTICLE_COMPACT: ShaderVariantSet = single(
    "vfx_particle_compact",
    "vfx/particle_compact.wgsl",
    PARTICLE_COMPACT_SRC,
    COMMON,
);

/// Sub-emitter release kernels (`cs_release`, `cs_commit`).
pub const PARTICLE_EVENTS: ShaderVariantSet = single(
    "vfx_particle_events",
    "vfx/particle_events.wgsl",
    PARTICLE_EVENTS_SRC,
    COMMON_VALUES_SHAPE,
);

/// Draw-order sort kernels (`cs_keys`, `cs_step`, `cs_write`).
pub const PARTICLE_SORT: ShaderVariantSet = single(
    "vfx_particle_sort",
    "vfx/particle_sort.wgsl",
    PARTICLE_SORT_SRC,
    COMMON,
);

/// Depth-buffer collision kernel (`cs_main`).
pub const PARTICLE_COLLISION: ShaderVariantSet = single(
    "vfx_particle_collision",
    "vfx/particle_collision.wgsl",
    PARTICLE_COLLISION_SRC,
    COMMON,
);

/// GPU particle draws (`vs_billboard`, `vs_mesh`, `vs_trail`, `fs_*`).
pub const DRAW_GPU: ShaderVariantSet = single(
    "vfx_draw_gpu",
    "vfx/draw_gpu.wgsl",
    DRAW_GPU_SRC,
    COMMON_VALUES,
);

/// CPU-instanced billboard and geometry shader; raw static WGSL, no imports.
pub const BILLBOARD: ShaderVariantSet = single(
    "vfx_billboard",
    "vfx/billboard.wgsl",
    crate::render::BILLBOARD_SHADER_SRC,
    &[],
);

const OUTPUT_DEPTH: ShaderVariantSet = ShaderVariantSet {
    name: "vfx_output_depth",
    root_path: "vfx/output_depth.wgsl",
    root_source: include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/output_depth.wgsl")),
    includes: &[(
        "fullscreen.wgsl",
        include_str!(concat!(env!("OUT_DIR"), "/shaders/fullscreen.wgsl")),
    )],
    define_sets: &[&[], &["CLEAR_OUTPUT_DEPTH"]],
};

/// Every shader variant set this crate ships, for AOT composition/validation.
pub const SHADER_VARIANT_SETS: &[ShaderVariantSet] = &[
    PARTICLE_SPAWN,
    PARTICLE_SIM,
    PARTICLE_COMPACT,
    PARTICLE_EVENTS,
    PARTICLE_SORT,
    PARTICLE_COLLISION,
    DRAW_GPU,
    BILLBOARD,
    OUTPUT_DEPTH,
];

#[cfg(test)]
#[path = "tests/shader_registry/mod.rs"]
mod tests;
