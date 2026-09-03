//! Static shader variant registry for acacia-ui-paint.
//!
//! Declares the WGSL modules this crate feeds to `wgpu` so they are
//! statically enumerable for AOT composition and validation via
//! [`acacia_shader::validate_variant_set`]. All five modules are fed as
//! plain static sources by `pipeline.rs` (rect, text, shadow, image, and
//! gradient pipelines) with no imports or defines.
//!
//! Sources are the minified `OUT_DIR` copies — byte-identical to what the
//! feed sites hand to `wgpu` — and canonical paths follow the workspace
//! `shaders/` layout used by the shader preprocessor.

use acacia_shader::ShaderVariantSet;

const UI_RECT: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_rect.wgsl"));
const UI_TEXT: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_text.wgsl"));
const UI_SHADOW: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_shadow.wgsl"));
const UI_IMAGE: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_image.wgsl"));
const UI_GRADIENT: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/ui/ui_gradient.wgsl"));

/// Every shader variant set acacia-ui-paint can feed to the GPU.
pub const VARIANT_SETS: &[ShaderVariantSet] = &[
    ShaderVariantSet {
        name: "ui_rect",
        root_path: "shaders/ui/ui_rect.wgsl",
        root_source: UI_RECT,
        includes: &[],
        define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
    },
    ShaderVariantSet {
        name: "ui_text",
        root_path: "shaders/ui/ui_text.wgsl",
        root_source: UI_TEXT,
        includes: &[],
        define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
    },
    ShaderVariantSet {
        name: "ui_shadow",
        root_path: "shaders/ui/ui_shadow.wgsl",
        root_source: UI_SHADOW,
        includes: &[],
        define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
    },
    ShaderVariantSet {
        name: "ui_image",
        root_path: "shaders/ui/ui_image.wgsl",
        root_source: UI_IMAGE,
        includes: &[],
        define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
    },
    ShaderVariantSet {
        name: "ui_gradient",
        root_path: "shaders/ui/ui_gradient.wgsl",
        root_source: UI_GRADIENT,
        includes: &[],
        define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
    },
];
