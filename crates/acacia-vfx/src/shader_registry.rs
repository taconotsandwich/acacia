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

macro_rules! vfx_shader_source {
    ($(#[$meta:meta])* $name:ident, $file:literal) => {
        $(#[$meta])*
        const $name: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/", $file));
    };
}

vfx_shader_source!(
    /// Shared definitions: the particle layout, program encoding, RNG and
    /// math every kernel imports.
    PARTICLE_COMMON_SRC,
    "particle_common.wgsl"
);
vfx_shader_source!(
    /// Value evaluation over a program's encoded values and curve texture.
    PARTICLE_VALUES_SRC,
    "particle_values.wgsl"
);
vfx_shader_source!(
    /// Emitter shape sampling.
    PARTICLE_SHAPE_SRC,
    "particle_shape.wgsl"
);
vfx_shader_source!(
    /// Spawn kernel (`cs_main`, `cs_commit`).
    PARTICLE_SPAWN_SRC,
    "particle_spawn.wgsl"
);
vfx_shader_source!(
    /// Simulation kernel (`cs_main`).
    PARTICLE_SIM_SRC,
    "particle_sim.wgsl"
);
vfx_shader_source!(
    /// Compaction kernels (`cs_reset`, `cs_main`, `cs_clear`).
    PARTICLE_COMPACT_SRC,
    "particle_compact.wgsl"
);
vfx_shader_source!(
    /// Sub-emitter release kernels (`cs_release`, `cs_commit`).
    PARTICLE_EVENTS_SRC,
    "particle_events.wgsl"
);
vfx_shader_source!(
    /// Draw-order sort keys and write-back (`cs_keys`, `cs_write`).
    PARTICLE_SORT_SRC,
    "particle_sort.wgsl"
);
vfx_shader_source!(
    /// Depth-buffer collision kernel (`cs_main`).
    PARTICLE_COLLISION_SRC,
    "particle_collision.wgsl"
);
vfx_shader_source!(
    /// GPU particle draws (`vs_billboard`, `vs_mesh`, `vs_trail`, `fs_*`).
    DRAW_GPU_SRC,
    "draw_gpu.wgsl"
);

const COMMON_CONSTANTS_PATH: &str = "common/constants.wgsl";
const COMMON_CONSTANTS_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl"));
const COMMON_SCREEN_UV_PATH: &str = "common/screen_uv.wgsl";
const COMMON_SCREEN_UV_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/screen_uv.wgsl"));
const COMMON_FULLSCREEN_PATH: &str = "common/fullscreen.wgsl";
const COMMON_FULLSCREEN_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/fullscreen.wgsl"));

/// Canonical import paths of the shared sources, as the kernels `#import`
/// them relative to `vfx/`.
const PARTICLE_COMMON_PATH: &str = "vfx/particle_common.wgsl";
/// See [`PARTICLE_COMMON_PATH`].
const PARTICLE_VALUES_PATH: &str = "vfx/particle_values.wgsl";
/// See [`PARTICLE_COMMON_PATH`].
const PARTICLE_SHAPE_PATH: &str = "vfx/particle_shape.wgsl";
const PARTICLE_SPAWN_COMMON_PATH: &str = "vfx/particle_spawn_common.wgsl";
const PARTICLE_SPAWN_COMMON_SRC: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/particle_spawn_common.wgsl"));
const DRAW_COMMON_PATH: &str = "vfx/draw_common.wgsl";
const DRAW_COMMON_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/draw_common.wgsl"));

/// The shared definitions only.
const COMMON: &[(&str, &str)] = &[
    (COMMON_CONSTANTS_PATH, COMMON_CONSTANTS_SRC),
    (PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC),
];

/// The shared definitions and value evaluation.
const COMMON_VALUES: &[(&str, &str)] = &[
    (COMMON_CONSTANTS_PATH, COMMON_CONSTANTS_SRC),
    (PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC),
    (PARTICLE_VALUES_PATH, PARTICLE_VALUES_SRC),
];

/// The shared definitions, value evaluation and shape sampling.
const COMMON_VALUES_SHAPE: &[(&str, &str)] = &[
    (COMMON_CONSTANTS_PATH, COMMON_CONSTANTS_SRC),
    (PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC),
    (PARTICLE_VALUES_PATH, PARTICLE_VALUES_SRC),
    (PARTICLE_SHAPE_PATH, PARTICLE_SHAPE_SRC),
    (PARTICLE_SPAWN_COMMON_PATH, PARTICLE_SPAWN_COMMON_SRC),
];

const COLLISION_INCLUDES: &[(&str, &str)] = &[
    (COMMON_CONSTANTS_PATH, COMMON_CONSTANTS_SRC),
    (COMMON_SCREEN_UV_PATH, COMMON_SCREEN_UV_SRC),
    (PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC),
];

const DRAW_GPU_INCLUDES: &[(&str, &str)] = &[
    (COMMON_CONSTANTS_PATH, COMMON_CONSTANTS_SRC),
    (PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC),
    (PARTICLE_VALUES_PATH, PARTICLE_VALUES_SRC),
    (DRAW_COMMON_PATH, DRAW_COMMON_SRC),
];

/// The shared definitions and the keyed sort's key encodings.
const COMMON_SORT_KEY: &[(&str, &str)] = &[
    (COMMON_CONSTANTS_PATH, COMMON_CONSTANTS_SRC),
    (PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC),
    (
        "render/sort_key.wgsl",
        include_str!(concat!(env!("OUT_DIR"), "/shaders/render/sort_key.wgsl")),
    ),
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

/// Draw-order sort keys and write-back (`cs_keys`, `cs_write`). The shared keyed sort runs between them.
pub const PARTICLE_SORT: ShaderVariantSet = single(
    "vfx_particle_sort",
    "vfx/particle_sort.wgsl",
    PARTICLE_SORT_SRC,
    COMMON_SORT_KEY,
);

/// Depth-buffer collision kernel (`cs_main`).
pub const PARTICLE_COLLISION: ShaderVariantSet = single(
    "vfx_particle_collision",
    "vfx/particle_collision.wgsl",
    PARTICLE_COLLISION_SRC,
    COLLISION_INCLUDES,
);

/// GPU particle draws (`vs_billboard`, `vs_mesh`, `vs_trail`, `fs_*`).
pub const DRAW_GPU: ShaderVariantSet = single("vfx_draw_gpu", "vfx/draw_gpu.wgsl", DRAW_GPU_SRC, DRAW_GPU_INCLUDES);

/// CPU-instanced billboard and geometry shader.
pub const BILLBOARD: ShaderVariantSet = single(
    "vfx_billboard",
    "vfx/billboard.wgsl",
    crate::render::BILLBOARD_SHADER_SRC,
    &[(DRAW_COMMON_PATH, DRAW_COMMON_SRC)],
);

const OUTPUT_DEPTH: ShaderVariantSet = ShaderVariantSet {
    name: "vfx_output_depth",
    root_path: "vfx/output_depth.wgsl",
    root_source: include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/output_depth.wgsl")),
    includes: &[
        (
            "fullscreen.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/fullscreen.wgsl")),
        ),
        (COMMON_FULLSCREEN_PATH, COMMON_FULLSCREEN_SRC),
    ],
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
