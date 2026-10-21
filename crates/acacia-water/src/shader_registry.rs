use acacia_shader::ShaderVariantSet;

pub const VARIANT_SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "water_cascades",
    root_path: "shaders/water/cascades.wgsl",
    root_source: include_str!("../../../shaders/water/cascades.wgsl"),
    includes: &[],
    define_sets: &[&[]],
}];
