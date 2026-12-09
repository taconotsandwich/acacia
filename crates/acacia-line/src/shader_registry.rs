//! Static shader variant registry for acacia-line.
//!
//! Declares the single WGSL module this crate feeds to the GPU so it is
//! statically enumerable for AOT composition and validation via
//! [`acacia_shader::validate_variant_set`]. The line/trail shader expands
//! each ribbon from its points in the vertex stage; the expansion maths
//! lives in the `shaders/line/ribbon.wgsl` include, which a compute root
//! can import as well. It has no defines.

use acacia_shader::ShaderVariantSet;

/// Every shader variant set acacia-line can feed to the GPU.
pub const VARIANT_SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "line",
    root_path: "shaders/line/line.wgsl",
    root_source: include_str!("../../../shaders/line/line.wgsl"),
    includes: &[
        (
            "shaders/line/ribbon.wgsl",
            include_str!("../../../shaders/line/ribbon.wgsl"),
        ),
        (
            "shaders/common/view_uniform.wgsl",
            include_str!("../../../shaders/common/view_uniform.wgsl"),
        ),
    ],
    define_sets: &[&[]],
}];
