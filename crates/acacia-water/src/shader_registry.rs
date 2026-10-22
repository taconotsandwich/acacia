use acacia_shader::ShaderVariantSet;

pub const VARIANT_SETS: &[ShaderVariantSet] = &[
    ShaderVariantSet {
        name: "water_cascades",
        root_path: "shaders/water/cascades.wgsl",
        root_source: include_str!("../../../shaders/water/cascades.wgsl"),
        includes: &[],
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "water_surface",
        root_path: "shaders/water/surface.wgsl",
        root_source: include_str!("../../../shaders/water/surface.wgsl"),
        includes: &[
            (
                "shaders/common/uniforms.wgsl",
                include_str!("../../../shaders/common/uniforms.wgsl"),
            ),
            (
                "shaders/common/math.wgsl",
                include_str!("../../../shaders/common/math.wgsl"),
            ),
            (
                "shaders/common/constants.wgsl",
                include_str!("../../../shaders/common/constants.wgsl"),
            ),
            (
                "shaders/light/types.wgsl",
                include_str!("../../../shaders/light/types.wgsl"),
            ),
        ],
        define_sets: &[&[]],
    },
];
