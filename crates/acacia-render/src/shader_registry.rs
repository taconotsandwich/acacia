//! Static shader variant registry for acacia-render.
//!
//! Declares every authored WGSL module together with the define sets its
//! runtime package lookups can request, so the whole variant space is
//! statically enumerable for AOT composition, validation, and backend compilation via
//! [`acacia_shader::validate_variant_set`].
//!
//! Feed sites covered:
//! * `ibl_brdf_lut.rs` / `ibl_prefilter.rs` / `ibl_irradiance.rs` — plain
//!   static compute modules.
//! * `immediate/gpu.rs` — the debug immediate-mode module.
//! * `gpu_cull.rs` + `gpu_cull/shader.rs` — one root composed with
//!   `instance.wgsl`/`hiz_test.wgsl` under the `HAS_HIZ`, `MULTI_BATCH`,
//!   `TWO_PHASE`, and `PHASE2` guards. The define sets below mirror the exact
//!   combinations the runtime resolver can produce (`cull_shader_source_with`
//!   over both booleans, plus the two-phase entry points, which force
//!   `HAS_HIZ` on).
//!
//! `camera_source.rs` and `compile.rs` contain no shader feeds: the former is
//! the camera/compositor source-provider contract, the latter is render-graph
//! (pass/resource) compilation. acacia-render has no runtime-provided shader
//! sources; every module it compiles is embedded below.
//!
//! Sources are the minified `OUT_DIR` copies used by the AOT compiler, and
//! canonical paths follow the workspace `shaders/` layout used by the shader
//! preprocessor.

use acacia_shader::ShaderVariantSet;

const IBL_BRDF_LUT: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ibl/brdf_lut.wgsl"));
const IBL_PREFILTER_ENV: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/ibl/prefilter_env.wgsl"));
const IBL_IRRADIANCE: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ibl/irradiance.wgsl"));
const IMMEDIATE: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/debug/immediate.wgsl"));
const GPU_CULL: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/cull/gpu_cull.wgsl"));
const COMMON_INSTANCE: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/common/instance.wgsl"));
const CULL_HIZ_TEST: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/cull/hiz_test.wgsl"));

pub const IBL_BRDF_LUT_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ibl_brdf_lut",
    root_path: "shaders/ibl/brdf_lut.wgsl",
    root_source: IBL_BRDF_LUT,
    includes: &[],
    define_sets: &[&[]],
};

pub const IBL_PREFILTER_ENV_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ibl_prefilter_env",
    root_path: "shaders/ibl/prefilter_env.wgsl",
    root_source: IBL_PREFILTER_ENV,
    includes: &[],
    define_sets: &[&[]],
};

pub const IBL_IRRADIANCE_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ibl_irradiance",
    root_path: "shaders/ibl/irradiance.wgsl",
    root_source: IBL_IRRADIANCE,
    includes: &[],
    define_sets: &[&[]],
};

pub const IMMEDIATE_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "immediate",
    root_path: "shaders/debug/immediate.wgsl",
    root_source: IMMEDIATE,
    includes: &[],
    define_sets: &[&[]],
};

pub const GPU_CULL_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "gpu_cull",
    root_path: "shaders/cull/gpu_cull.wgsl",
    root_source: GPU_CULL,
    includes: &[
        ("shaders/common/instance.wgsl", COMMON_INSTANCE),
        ("shaders/cull/hiz_test.wgsl", CULL_HIZ_TEST),
    ],
    define_sets: &[
        &[],
        &["HAS_HIZ"],
        &["MULTI_BATCH"],
        &["HAS_HIZ", "MULTI_BATCH"],
        &["HAS_HIZ", "TWO_PHASE"],
        &["HAS_HIZ", "PHASE2"],
    ],
};

/// Shader surface installed by the shared render package in both 2D and 3D players.
pub const SHARED_VARIANT_SETS: &[ShaderVariantSet] = &[];

/// Additional shader surface installed only by the 3D render package.
pub const RENDER3D_VARIANT_SETS: &[ShaderVariantSet] = &[
    IMMEDIATE_VARIANTS,
    IBL_BRDF_LUT_VARIANTS,
    IBL_PREFILTER_ENV_VARIANTS,
    IBL_IRRADIANCE_VARIANTS,
    GPU_CULL_VARIANTS,
];

/// Every shader variant set acacia-render can feed to the GPU.
pub const VARIANT_SETS: &[ShaderVariantSet] = &[
    IBL_BRDF_LUT_VARIANTS,
    IBL_PREFILTER_ENV_VARIANTS,
    IBL_IRRADIANCE_VARIANTS,
    IMMEDIATE_VARIANTS,
    GPU_CULL_VARIANTS,
];
