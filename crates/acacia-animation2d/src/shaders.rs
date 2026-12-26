//! Shader package names and build-time WGSL variant registries for 2D skeletal
//! rendering (`skeleton2d` and `skeleton2d_lit`).

/// Shader variant-set name for unlit 2D skeletal draws.
pub const SKELETON2D_SHADER_NAME: &str = "skeleton2d";

/// Shader variant-set name for lit 2D skeletal draws (color + normal MRT).
pub const SKELETON2D_LIT_SHADER_NAME: &str = "skeleton2d_lit";

/// Minified WGSL source of `skeleton2d.wgsl` exposed for AOT baking.
#[cfg(feature = "shader-authoring")]
pub const SKELETON2D_SHADER_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/skeleton2d.wgsl"));

#[cfg(feature = "shader-authoring")]
const SKELETON2D_INCLUDES: &[(&str, &str)] = &[
    (
        "shaders/common/view_uniform.wgsl",
        include_str!(concat!(env!("OUT_DIR"), "/shaders/common/view_uniform.wgsl")),
    ),
    (
        "shaders/common/color.wgsl",
        include_str!(concat!(env!("OUT_DIR"), "/shaders/common/color.wgsl")),
    ),
];

#[cfg(feature = "shader-authoring")]
const SKELETON2D_DISPLAY_VARIANT: acacia_shader::ShaderVariantSet = acacia_shader::ShaderVariantSet {
    name: SKELETON2D_SHADER_NAME,
    root_path: "skeleton2d.wgsl",
    root_source: SKELETON2D_SHADER_SRC,
    includes: SKELETON2D_INCLUDES,
    define_sets: &[
        &[],
        &["PREMULTIPLIED_ALPHA"],
        &["TARGET_NEEDS_SRGB_ENCODE"],
        &["PREMULTIPLIED_ALPHA", "TARGET_NEEDS_SRGB_ENCODE"],
    ],
};

#[cfg(feature = "shader-authoring")]
const SKELETON2D_LIT_VARIANT: acacia_shader::ShaderVariantSet = acacia_shader::ShaderVariantSet {
    name: SKELETON2D_LIT_SHADER_NAME,
    root_path: "skeleton2d.wgsl",
    root_source: SKELETON2D_SHADER_SRC,
    includes: SKELETON2D_INCLUDES,
    define_sets: &[&["LIT"], &["LIT", "PREMULTIPLIED_ALPHA"]],
};

/// All WGSL shader variant sets owned by `acacia-animation2d`.
#[cfg(feature = "shader-authoring")]
pub const SKELETON2D_SHADER_VARIANTS: &[acacia_shader::ShaderVariantSet] =
    &[SKELETON2D_DISPLAY_VARIANT, SKELETON2D_LIT_VARIANT];

/// Unlit display/scene-referred 2D skeletal shader variants.
#[cfg(feature = "shader-authoring")]
pub const SKELETON2D_DISPLAY_SHADER_VARIANTS: &[acacia_shader::ShaderVariantSet] = &[SKELETON2D_DISPLAY_VARIANT];

/// Lit 2D skeletal shader variants writing color + normal MRT for `Light2D`.
#[cfg(feature = "shader-authoring")]
pub const SKELETON2D_LIT_SHADER_VARIANTS: &[acacia_shader::ShaderVariantSet] = &[SKELETON2D_LIT_VARIANT];
