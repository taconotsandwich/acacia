//! Static shader variant registry for acacia-ui-paint.
//!
//! Declares the WGSL modules this crate feeds to `wgpu` so they are
//! statically enumerable for AOT composition and validation via
//! [`acacia_shader::validate_variant_set`]. All seven modules are fed as
//! plain static sources by `pipeline.rs` for primitives, compositing and clip masks.
//!
//! Sources are the minified `OUT_DIR` copies — byte-identical to what the
//! feed sites hand to `wgpu` — and canonical paths follow the workspace
//! `shaders/` layout used by the shader preprocessor.

use acacia_shader::ShaderVariantSet;

const UI_PATH: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_path.wgsl"));
const UI_RECT: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_rect.wgsl"));
const UI_TEXT: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_text.wgsl"));
const UI_SHADOW: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_shadow.wgsl"));
const UI_IMAGE: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_image.wgsl"));
const UI_GRADIENT: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_gradient.wgsl"));
const UI_COMPOSITE: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_composite.wgsl"));
const UI_CLIP_MASK: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_clip_mask.wgsl"));
const UI_COMMON: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_common.wgsl"));
const COMMON_COLOR: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/color.wgsl"));

const UI_INCLUDES: &[(&str, &str)] = &[
    ("shaders/ui/ui_common.wgsl", UI_COMMON),
    ("shaders/common/color.wgsl", COMMON_COLOR),
];

/// Every shader variant set acacia-ui-paint can feed to the GPU.
pub const VARIANT_SETS: &[ShaderVariantSet] = &[
    ShaderVariantSet {
        name: "ui_path",
        root_path: "shaders/ui/ui_path.wgsl",
        root_source: UI_PATH,
        includes: UI_INCLUDES,
        define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
    },
    ShaderVariantSet {
        name: "ui_rect",
        root_path: "shaders/ui/ui_rect.wgsl",
        root_source: UI_RECT,
        includes: UI_INCLUDES,
        define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
    },
    ShaderVariantSet {
        name: "ui_text",
        root_path: "shaders/ui/ui_text.wgsl",
        root_source: UI_TEXT,
        includes: UI_INCLUDES,
        define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
    },
    ShaderVariantSet {
        name: "ui_shadow",
        root_path: "shaders/ui/ui_shadow.wgsl",
        root_source: UI_SHADOW,
        includes: UI_INCLUDES,
        define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
    },
    ShaderVariantSet {
        name: "ui_image",
        root_path: "shaders/ui/ui_image.wgsl",
        root_source: UI_IMAGE,
        includes: UI_INCLUDES,
        define_sets: &[
            &[],
            &["TARGET_NEEDS_SRGB_ENCODE"],
            &["PLANAR_YUV"],
            &["PLANAR_YUV", "TARGET_NEEDS_SRGB_ENCODE"],
            &["NV12_YUV"],
            &["NV12_YUV", "TARGET_NEEDS_SRGB_ENCODE"],
        ],
    },
    ShaderVariantSet {
        name: "ui_gradient",
        root_path: "shaders/ui/ui_gradient.wgsl",
        root_source: UI_GRADIENT,
        includes: UI_INCLUDES,
        define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
    },
    // Compositing decodes sampled linear surfaces into CSS sRGB for filters
    // and blend modes unless the target format already holds encoded sRGB.
    ShaderVariantSet {
        name: "ui_composite",
        root_path: "shaders/ui/ui_composite.wgsl",
        root_source: UI_COMPOSITE,
        includes: UI_INCLUDES,
        define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
    },
    // A clip mask writes no colour at all, so there is nothing about it that
    // could depend on how the target encodes one.
    ShaderVariantSet {
        name: "ui_clip_mask",
        root_path: "shaders/ui/ui_clip_mask.wgsl",
        root_source: UI_CLIP_MASK,
        includes: UI_INCLUDES,
        define_sets: &[&[]],
    },
];
