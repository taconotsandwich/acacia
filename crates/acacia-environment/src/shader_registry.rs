use acacia_shader::ShaderVariantSet;

const ATMOSPHERE_INCLUDES: &[(&str, &str)] = &[
    (
        "shaders/sky/atmosphere.wgsl",
        include_str!("../../../shaders/sky/atmosphere.wgsl"),
    ),
    (
        "shaders/common/constants.wgsl",
        include_str!("../../../shaders/common/constants.wgsl"),
    ),
    (
        "shaders/fullscreen.wgsl",
        include_str!("../../../shaders/fullscreen.wgsl"),
    ),
];

const PHYSICAL_SKY_INCLUDES: &[(&str, &str)] = &[
    (
        "shaders/sky/atmosphere.wgsl",
        include_str!("../../../shaders/sky/atmosphere.wgsl"),
    ),
    (
        "shaders/common/constants.wgsl",
        include_str!("../../../shaders/common/constants.wgsl"),
    ),
    (
        "shaders/common/uniforms.wgsl",
        include_str!("../../../shaders/common/uniforms.wgsl"),
    ),
    (
        "shaders/public/render/camera.wgsl",
        include_str!("../../../shaders/public/render/camera.wgsl"),
    ),
    (
        "shaders/common/view_ray.wgsl",
        include_str!("../../../shaders/common/view_ray.wgsl"),
    ),
];

pub const VARIANT_SETS: &[ShaderVariantSet] = &[
    ShaderVariantSet {
        name: "sky_transmittance_lut",
        root_path: "shaders/sky/transmittance_lut.wgsl",
        root_source: include_str!("../../../shaders/sky/transmittance_lut.wgsl"),
        includes: ATMOSPHERE_INCLUDES,
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "sky_multiscattering_lut",
        root_path: "shaders/sky/multiscattering_lut.wgsl",
        root_source: include_str!("../../../shaders/sky/multiscattering_lut.wgsl"),
        includes: ATMOSPHERE_INCLUDES,
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "sky_view_lut",
        root_path: "shaders/sky/sky_view_lut.wgsl",
        root_source: include_str!("../../../shaders/sky/sky_view_lut.wgsl"),
        includes: ATMOSPHERE_INCLUDES,
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "physical_sky",
        root_path: "shaders/sky/physical_sky.wgsl",
        root_source: include_str!("../../../shaders/sky/physical_sky.wgsl"),
        includes: PHYSICAL_SKY_INCLUDES,
        define_sets: &[&[]],
    },
];
