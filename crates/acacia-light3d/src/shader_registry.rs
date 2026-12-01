//! Static shader variant registry for acacia-light3d.
//!
//! Declares every authored WGSL module together with the define sets its
//! runtime package lookups can request, so the whole variant space is
//! statically enumerable for AOT composition, validation, and backend
//! compilation via [`acacia_shader::validate_variant_set`].
//!
//! Feed sites covered:
//! * `lighting_lookup.rs` / `ibl_filter.rs` — plain static compute modules,
//!   each with a single define-free variant.
//!
//! `components.rs`, `node_descriptors.rs` and `bake.rs` contain no shader
//! feeds, and the shadow atlas is rendered with the material pipeline's
//! depth shaders, which acacia-material declares.
//!
//! Sources are the minified `OUT_DIR` copies used by the AOT compiler, and
//! canonical paths follow the workspace `shaders/` layout used by the shader
//! preprocessor.

use acacia_shader::ShaderVariantSet;

const CUBE_FACE: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/cube_face.wgsl"));
const COMMON_CONSTANTS: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl"));
const IBL_SAMPLING: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ibl/sampling.wgsl"));

const IBL_BRDF_LUT: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ibl/brdf_lut.wgsl"));
const IBL_PREFILTER_ENV: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ibl/prefilter_env.wgsl"));

pub const IBL_BRDF_LUT_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ibl_brdf_lut",
    root_path: "shaders/ibl/brdf_lut.wgsl",
    root_source: IBL_BRDF_LUT,
    includes: &[
        ("shaders/common/constants.wgsl", COMMON_CONSTANTS),
        ("shaders/ibl/sampling.wgsl", IBL_SAMPLING),
    ],
    define_sets: &[&[]],
};

pub const IBL_PREFILTER_ENV_VARIANTS: ShaderVariantSet = ShaderVariantSet {
    name: "ibl_prefilter_env",
    root_path: "shaders/ibl/prefilter_env.wgsl",
    root_source: IBL_PREFILTER_ENV,
    includes: &[
        ("shaders/common/cube_face.wgsl", CUBE_FACE),
        ("shaders/common/constants.wgsl", COMMON_CONSTANTS),
        ("shaders/ibl/sampling.wgsl", IBL_SAMPLING),
    ],
    define_sets: &[&[]],
};

/// Every shader variant set acacia-light3d can feed to the GPU.
pub const VARIANT_SETS: &[ShaderVariantSet] = &[IBL_BRDF_LUT_VARIANTS, IBL_PREFILTER_ENV_VARIANTS];
