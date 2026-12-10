//! Static shader variant registry for acacia-render3d.
//!
//! Declares every authored WGSL module together with the define sets its
//! runtime package lookups can request, so the whole variant space is
//! statically enumerable for AOT composition, validation, and backend
//! compilation via [`acacia_shader::validate_variant_set`].
//!
//! Feed sites covered:
//! * `gpu_cull.rs` + `gpu_cull/shader.rs` — one root composed with
//!   `instance.wgsl`/`hiz_test.wgsl` under the `HAS_HIZ`, `MULTI_BATCH`,
//!   `TWO_PHASE`, and `PHASE2` guards. The define sets below mirror the exact
//!   combinations the runtime resolver can produce (`cull_shader_source_with`
//!   over both booleans, plus the two-phase entry points, which force
//!   `HAS_HIZ` on).
//! * `skinned_mesh/pipeline.rs` — two fixed compute variants: one deforms the
//!   canonical bind-pose vertex stream by active morph targets and packed skin
//!   inputs, the other rebuilds normals and tangents from deformed positions.
//!
//! Sources are the minified `OUT_DIR` copies used by the AOT compiler, and
//! canonical paths follow the workspace `shaders/` layout used by the shader
//! preprocessor.

use acacia_shader::ShaderVariantSet;

const GPU_CULL: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/cull/gpu_cull.wgsl"));
const COMMON_HIZ: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/hiz.wgsl"));
const COMMON_INSTANCE: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/instance.wgsl"));
const CULL_HIZ_TEST: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/cull/hiz_test.wgsl"));
const SKINNED_DEFORM: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/skinning/deform.wgsl"));
const SKINNED_SURFACE_FRAME: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/skinning/surface_frame.wgsl"));

pub const GPU_CULL_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "gpu_cull",
    root_path: "shaders/cull/gpu_cull.wgsl",
    root_source: GPU_CULL,
    includes: &[
        ("shaders/common/hiz.wgsl", COMMON_HIZ),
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

pub const SKINNED_DEFORM_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "skinned_deform",
    root_path: "shaders/skinning/deform.wgsl",
    root_source: SKINNED_DEFORM,
    includes: &[],
    define_sets: &[&[]],
};

pub const SKINNED_SURFACE_FRAME_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "skinned_surface_frame",
    root_path: "shaders/skinning/surface_frame.wgsl",
    root_source: SKINNED_SURFACE_FRAME,
    includes: &[],
    define_sets: &[&[]],
};

/// Every shader variant set acacia-render3d can feed to the GPU.
pub const VARIANT_SETS: &[ShaderVariantSet] = &[
    GPU_CULL_VARIANTS,
    SKINNED_DEFORM_VARIANTS,
    SKINNED_SURFACE_FRAME_VARIANTS,
];
