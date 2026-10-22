/// Source for [`sprite.wgsl`] — embedded into the binary at compile time.
#[cfg(feature = "shader-authoring")]
pub const SPRITE_SHADER_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/sprite.wgsl"));

/// Source for [`sprite_lit.wgsl`] — the MRT variant emitting color + normal.
/// Selected at pipeline build time when `LightPlugin2D` is installed.
///
/// This remains a separate static module rather than a preprocessor variant of
/// the base sprite shader, so each module has an independent baked package.
#[cfg(feature = "shader-authoring")]
pub const SPRITE_LIT_SHADER_SRC: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/sprite_lit.wgsl"));

/// Every authored WGSL module this crate registers for AOT compilation, as
/// statically enumerable shader variant sets. The lit MRT variant is a separate static module
/// rather than a define of the base sprite shader (see
/// [`SPRITE_LIT_SHADER_SRC`]). Its world-lighting variant includes the shared
/// 2D light evaluation. Variants cover atlas alpha modes and target encoding.
/// The base shader's variants for a
/// scene-referred target, such as a 3D camera's or the `hdr` a 2D post chain
/// tone maps, register as a set of their own, which only a player with 2D
/// rendering and either 3D rendering or post effects selects.
///
/// `tests/integration/shader_parse.rs` validates every entry through
/// `acacia_shader::validate_variant_set`; AOT staging enumerates this
/// registry to learn the crate's full shader surface without scanning
/// source.
#[cfg(feature = "shader-authoring")]
pub const SPRITE_SHADER_VARIANTS: &[ShaderVariantSet] = &[SPRITE_VARIANT];

#[cfg(feature = "shader-authoring")]
pub const SPRITE_LIT_SHADER_VARIANTS: &[ShaderVariantSet] = &[SPRITE_LIT_VARIANT, SPRITE_WORLD_LIT_VARIANT];

#[cfg(feature = "shader-authoring")]
pub const SPRITE_SCENE_REFERRED_SHADER_VARIANTS: &[ShaderVariantSet] =
    &[SPRITE_SCENE_REFERRED_VARIANT];

#[cfg(feature = "shader-authoring")]
pub const RENDER2D_SHADER_VARIANTS: &[ShaderVariantSet] = &[
    SPRITE_VARIANT,
    SPRITE_SCENE_REFERRED_VARIANT,
    SPRITE_LIT_VARIANT,
    SPRITE_WORLD_LIT_VARIANT,
];

#[cfg(feature = "shader-authoring")]
pub const SPRITE_VARIANT: ShaderVariantSet = ShaderVariantSet {
    name: SPRITE_SHADER,
    root_path: "sprite.wgsl",
    root_source: SPRITE_SHADER_SRC,
    includes: &[],
    define_sets: DISPLAY_DEFINE_SETS,
};

/// The base sprite shader drawing into scene-referred light.
#[cfg(feature = "shader-authoring")]
pub const SPRITE_SCENE_REFERRED_VARIANT: ShaderVariantSet = ShaderVariantSet {
    name: SPRITE_SCENE_REFERRED_SHADER,
    root_path: "sprite.wgsl",
    root_source: SPRITE_SHADER_SRC,
    includes: &[],
    define_sets: SCENE_REFERRED_DEFINE_SETS,
};

const SPRITE_SHADER: &str = "sprite";
const SPRITE_SCENE_REFERRED_SHADER: &str = "sprite_scene_referred";

#[cfg(feature = "shader-authoring")]
pub const SPRITE_LIT_VARIANT: ShaderVariantSet = ShaderVariantSet {
    name: "sprite_lit",
    root_path: "sprite_lit.wgsl",
    root_source: SPRITE_LIT_SHADER_SRC,
    includes: &[],
    define_sets: LINEAR_DEFINE_SETS,
};

#[cfg(feature = "shader-authoring")]
pub const SPRITE_WORLD_LIT_VARIANT: ShaderVariantSet = ShaderVariantSet {
    name: "sprite_world_lit",
    root_path: "sprite_lit.wgsl",
    root_source: SPRITE_LIT_SHADER_SRC,
    includes: &[
        ("shaders/light2d/types.wgsl", include_str!(concat!(env!("OUT_DIR"), "/shaders/light2d/types.wgsl"))),
        ("shaders/light2d/evaluate.wgsl", include_str!(concat!(env!("OUT_DIR"), "/shaders/light2d/evaluate.wgsl"))),
    ],
    define_sets: &[
        &["FORWARD_LIGHTING"], &["FORWARD_LIGHTING", "PREMULTIPLIED_ALPHA"],
    ],
};

/// Every define set [`sprite_defines`] can produce for a display target.
/// `PREMULTIPLIED_ALPHA` scales RGB by the tint alpha for premultiplied
/// atlases, whose blend does not apply the source alpha to color;
/// `TARGET_NEEDS_SRGB_ENCODE` encodes the output for non-sRGB targets.
#[cfg(feature = "shader-authoring")]
const DISPLAY_DEFINE_SETS: &[&[&str]] = &[
    &[],
    &["TARGET_NEEDS_SRGB_ENCODE"],
    &["PREMULTIPLIED_ALPHA"],
    &["PREMULTIPLIED_ALPHA", "TARGET_NEEDS_SRGB_ENCODE"],
];

/// Every define set [`sprite_defines`] can produce for a target holding
/// linear display light, where only the atlas alpha mode varies.
#[cfg(feature = "shader-authoring")]
const LINEAR_DEFINE_SETS: &[&[&str]] = &[&[], &["PREMULTIPLIED_ALPHA"]];

/// Every define set [`sprite_defines`] can produce for a scene-referred
/// target, where `SCENE_REFERRED_TARGET` writes linear light scaled by the
/// view's colour scale.
#[cfg(feature = "shader-authoring")]
const SCENE_REFERRED_DEFINE_SETS: &[&[&str]] = &[
    &["SCENE_REFERRED_TARGET"],
    &["PREMULTIPLIED_ALPHA", "SCENE_REFERRED_TARGET"],
];
