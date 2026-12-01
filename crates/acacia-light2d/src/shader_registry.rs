//! Static shader variant registry for acacia-light2d.
//!
//! Declares the WGSL modules this crate feeds to `wgpu` so they are
//! statically enumerable for AOT composition and validation via
//! [`acacia_shader::validate_variant_set`]. The lighting composite includes
//! the light types and evaluation shared with world sprites:
//!
//! * `render_feature.rs` — the 2D lighting composite (`light2d.wgsl`), with
//!   `TARGET_NEEDS_SRGB_ENCODE` for a target whose format does not encode to
//!   sRGB on store.
//! * `shadow_pass.rs` — the 2D shadow-geometry pass (`shadow2d.wgsl`), with
//!   no defines.
//!
//! Sources are the minified `OUT_DIR` copies — byte-identical to what the
//! feed sites hand to `wgpu` — and canonical paths follow the workspace
//! `shaders/` layout used by the shader preprocessor.

use acacia_shader::ShaderVariantSet;

const LIGHT2D: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/light2d/light2d.wgsl"));
const SHADOW2D: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/light2d/shadow2d.wgsl"));

/// Every shader variant set acacia-light2d can feed to the GPU.
pub const VARIANT_SETS: &[ShaderVariantSet] = &[
    ShaderVariantSet {
        name: "light2d",
        root_path: "shaders/light2d/light2d.wgsl",
        root_source: LIGHT2D,
        includes: &[
            (
                "shaders/fullscreen.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/fullscreen.wgsl")),
            ),
            (
                "shaders/common/fullscreen.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/fullscreen.wgsl")),
            ),
            (
                "shaders/common/color.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/color.wgsl")),
            ),
            (
                "shaders/light2d/types.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/light2d/types.wgsl")),
            ),
            (
                "shaders/light2d/evaluate.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/light2d/evaluate.wgsl")),
            ),
        ],
        define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
    },
    ShaderVariantSet {
        name: "shadow2d",
        root_path: "shaders/light2d/shadow2d.wgsl",
        root_source: SHADOW2D,
        includes: &[],
        define_sets: &[&[]],
    },
];
