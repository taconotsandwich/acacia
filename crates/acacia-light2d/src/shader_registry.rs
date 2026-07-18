//! Static shader variant registry for acacia-light2d.
//!
//! Declares the WGSL modules this crate feeds to `wgpu` so they are
//! statically enumerable for AOT composition and validation via
//! [`acacia_shader::validate_variant_set`]. Both feed sites hand a plain
//! static module to the GPU with no imports or defines:
//!
//! * `render_feature.rs` — the 2D lighting composite (`light2d.wgsl`).
//! * `shadow_pass.rs` — the 2D shadow-geometry pass (`shadow2d.wgsl`).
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
        includes: &[],
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "shadow2d",
        root_path: "shaders/light2d/shadow2d.wgsl",
        root_source: SHADOW2D,
        includes: &[],
        define_sets: &[&[]],
    },
];
