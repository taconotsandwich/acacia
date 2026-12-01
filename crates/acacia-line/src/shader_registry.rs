//! Static shader variant registry for acacia-line.
//!
//! Declares the single WGSL module this crate feeds to `wgpu` so it is
//! statically enumerable for AOT composition and validation via
//! [`acacia_shader::validate_variant_set`]. The line/trail ribbon shader is
//! an inline Rust constant in `gpu.rs` rather than a file under the
//! workspace `shaders/` tree, so its canonical path names that source
//! location; it has no imports or defines.

use acacia_shader::ShaderVariantSet;

use crate::gpu::LINE_SHADER;

/// Every shader variant set acacia-line can feed to the GPU.
pub const VARIANT_SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "line",
    root_path: "crates/acacia-line/src/gpu.rs",
    root_source: LINE_SHADER,
    includes: &[(
        "shaders/common/view_uniform.wgsl",
        include_str!("../../../shaders/common/view_uniform.wgsl"),
    )],
    define_sets: &[&[]],
}];
