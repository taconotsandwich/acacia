pub const SHAPE_SHADER_VARIANTS: &[acacia_shader::ShaderVariantSet] =
    &[acacia_shader::ShaderVariantSet {
        name: "terrain2d",
        root_path: "terrain2d.wgsl",
        root_source: include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain2d.wgsl")),
        includes: &[],
        define_sets: &[
            &[],
            &["LIT"],
            &["TARGET_NEEDS_SRGB_ENCODE"],
            &["LIT", "TARGET_NEEDS_SRGB_ENCODE"],
        ],
    }];
