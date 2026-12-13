#[cfg(feature = "shader-authoring")]
use acacia_shader::ShaderVariantSet;

/// Source for [`sprite.wgsl`] — embedded into the binary at compile time.
#[cfg(feature = "shader-authoring")]
pub const SPRITE_SHADER_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/sprite.wgsl"));

/// Source for [`sprite_lit.wgsl`] — the MRT variant emitting color + normal.
/// Selected at pipeline build time when `LightPlugin2D` is installed.
///
/// This remains a separate static module rather than a preprocessor variant of
/// the base sprite shader, so each module has an independent baked package.
#[cfg(feature = "shader-authoring")]
pub const SPRITE_LIT_SHADER_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/sprite_lit.wgsl"));

/// Source for [`sprite_cull.wgsl`] — GPU sprite culling, key emission,
/// instance packing, and indirect slice argument construction.
#[cfg(feature = "shader-authoring")]
pub const SPRITE_CULL_SHADER_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/sprite_cull.wgsl"));

/// Every authored WGSL module this crate registers for AOT compilation, as
/// statically enumerable shader variant sets. The lit MRT variant is a separate static module
/// rather than a define of the base sprite shader (see
/// [`SPRITE_LIT_SHADER_SRC`]). Its world-lighting variant includes the shared
/// 2D light evaluation. Variants cover atlas alpha modes, bindless arrays and target encoding.
///
/// `tests/integration/shader_parse.rs` validates every entry through
/// `acacia_shader::validate_variant_set`; AOT staging enumerates this
/// registry to learn the crate's full shader surface without scanning
/// source.
#[cfg(feature = "shader-authoring")]
pub const SPRITE_SHADER_VARIANTS: &[ShaderVariantSet] = &[SPRITE_VARIANT, SPRITE_CULL_VARIANT];

#[cfg(feature = "shader-authoring")]
pub const SPRITE_LIT_SHADER_VARIANTS: &[ShaderVariantSet] = &[SPRITE_LIT_VARIANT, SPRITE_WORLD_LIT_VARIANT];

#[cfg(feature = "shader-authoring")]
pub const RENDER2D_SHADER_VARIANTS: &[ShaderVariantSet] = &[
    SPRITE_VARIANT,
    SPRITE_CULL_VARIANT,
    SPRITE_LIT_VARIANT,
    SPRITE_WORLD_LIT_VARIANT,
];

#[cfg(feature = "shader-authoring")]
const SPRITE_COMMON_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/sprite_common.wgsl"));
#[cfg(feature = "shader-authoring")]
const COMMON_COLOR_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/color.wgsl"));
#[cfg(feature = "shader-authoring")]
const COMMON_VIEW_UNIFORM_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/view_uniform.wgsl"));
#[cfg(feature = "shader-authoring")]
const COMMON_FULLSCREEN_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/fullscreen.wgsl"));

#[cfg(feature = "shader-authoring")]
pub const SPRITE_VARIANT: ShaderVariantSet = ShaderVariantSet {
    name: SPRITE_SHADER,
    root_path: "sprite.wgsl",
    root_source: SPRITE_SHADER_SRC,
    includes: &[
        ("sprite_common.wgsl", SPRITE_COMMON_SRC),
        ("shaders/common/color.wgsl", COMMON_COLOR_SRC),
        ("shaders/common/view_uniform.wgsl", COMMON_VIEW_UNIFORM_SRC),
        ("shaders/common/fullscreen.wgsl", COMMON_FULLSCREEN_SRC),
        (
            "shaders/common/motion.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/motion.wgsl")),
        ),
        (
            "shaders/common/screen_uv.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/screen_uv.wgsl")),
        ),
        (
            "shaders/public/render/camera.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/public/render/camera.wgsl")),
        ),
    ],
    define_sets: DISPLAY_DEFINE_SETS,
};

pub(super) const SPRITE_SHADER: &str = "sprite";
pub(super) const SPRITE_CULL_SHADER: &str = "sprite_cull";

#[cfg(feature = "shader-authoring")]
pub const SPRITE_CULL_VARIANT: ShaderVariantSet = ShaderVariantSet {
    name: SPRITE_CULL_SHADER,
    root_path: "sprite_cull.wgsl",
    root_source: SPRITE_CULL_SHADER_SRC,
    includes: &[(
        "shaders/render/sort_key.wgsl",
        include_str!(concat!(env!("OUT_DIR"), "/shaders/render/sort_key.wgsl")),
    )],
    define_sets: &[&[]],
};

#[cfg(feature = "shader-authoring")]
pub const SPRITE_LIT_VARIANT: ShaderVariantSet = ShaderVariantSet {
    name: "sprite_lit",
    root_path: "sprite_lit.wgsl",
    root_source: SPRITE_LIT_SHADER_SRC,
    includes: &[
        ("sprite_common.wgsl", SPRITE_COMMON_SRC),
        ("shaders/common/color.wgsl", COMMON_COLOR_SRC),
        ("shaders/common/view_uniform.wgsl", COMMON_VIEW_UNIFORM_SRC),
        ("shaders/common/fullscreen.wgsl", COMMON_FULLSCREEN_SRC),
    ],
    define_sets: LINEAR_DEFINE_SETS,
};

#[cfg(feature = "shader-authoring")]
pub const SPRITE_WORLD_LIT_VARIANT: ShaderVariantSet = ShaderVariantSet {
    name: "sprite_world_lit",
    root_path: "sprite_lit.wgsl",
    root_source: SPRITE_LIT_SHADER_SRC,
    includes: &[
        ("sprite_common.wgsl", SPRITE_COMMON_SRC),
        ("shaders/common/color.wgsl", COMMON_COLOR_SRC),
        ("shaders/common/view_uniform.wgsl", COMMON_VIEW_UNIFORM_SRC),
        ("shaders/common/fullscreen.wgsl", COMMON_FULLSCREEN_SRC),
        (
            "shaders/light2d/types.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/light2d/types.wgsl")),
        ),
        (
            "shaders/light2d/evaluate.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/light2d/evaluate.wgsl")),
        ),
    ],
    define_sets: &[
        &["FORWARD_LIGHTING"],
        &["FORWARD_LIGHTING", "PREMULTIPLIED_ALPHA"],
        &["FORWARD_LIGHTING", "BINDLESS"],
    ],
};

/// Every define set [`sprite_defines`] can produce. `PREMULTIPLIED_ALPHA`
/// scales RGB by the tint alpha for premultiplied atlases, whose blend does
/// not apply the source alpha to color; `BINDLESS` handles both alpha modes
/// per instance with a unified `(One, OneMinusSrcAlpha)` blend;
/// `TARGET_NEEDS_SRGB_ENCODE` encodes the output for non-sRGB display targets.
#[cfg(feature = "shader-authoring")]
const DISPLAY_DEFINE_SETS: &[&[&str]] = &[
    &[],
    &["TARGET_NEEDS_SRGB_ENCODE"],
    &["PREMULTIPLIED_ALPHA"],
    &["PREMULTIPLIED_ALPHA", "TARGET_NEEDS_SRGB_ENCODE"],
    &["BINDLESS"],
    &["BINDLESS", "TARGET_NEEDS_SRGB_ENCODE"],
];

/// Every define set [`sprite_defines`] can produce for a target holding
/// linear display light, where only the atlas alpha mode or bindless mode varies.
#[cfg(feature = "shader-authoring")]
const LINEAR_DEFINE_SETS: &[&[&str]] = &[&[], &["PREMULTIPLIED_ALPHA"], &["BINDLESS"]];
