//! The environment package's shader groups for player bakes, and the sky and
//! cloud shader registry they draw from.

#![forbid(unsafe_code)]

use acacia_shader::ShaderVariantSet;
use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[ShaderGroup {
    name: "acacia-environment",
    requires: &[&["acacia-environment3d"]],
    sets: VARIANT_SETS,
}];

pub fn register(registry: &mut ShaderRegistry) {
    registry
        .registries
        .push(("acacia-environment", VARIANT_SETS));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}

const ATMOSPHERE: (&str, &str) = (
    "shaders/sky/atmosphere.wgsl",
    include_str!("../../../shaders/sky/atmosphere.wgsl"),
);
const CONSTANTS: (&str, &str) = (
    "shaders/common/constants.wgsl",
    include_str!("../../../shaders/common/constants.wgsl"),
);
const FULLSCREEN: (&str, &str) = (
    "shaders/fullscreen.wgsl",
    include_str!("../../../shaders/fullscreen.wgsl"),
);
const SKY_LUMINANCE: (&str, &str) = (
    "shaders/sky/sky_luminance.wgsl",
    include_str!("../../../shaders/sky/sky_luminance.wgsl"),
);
const CUBE_FACE: (&str, &str) = (
    "shaders/common/cube_face.wgsl",
    include_str!("../../../shaders/common/cube_face.wgsl"),
);

const SH_L2: (&str, &str) = (
    "shaders/common/sh_l2.wgsl",
    include_str!("../../../shaders/common/sh_l2.wgsl"),
);

const ATMOSPHERE_INCLUDES: &[(&str, &str)] = &[ATMOSPHERE, CONSTANTS, FULLSCREEN];

const SKY_VIEW_INCLUDES: &[(&str, &str)] = &[ATMOSPHERE, CONSTANTS, SKY_LUMINANCE, FULLSCREEN];

const PHYSICAL_SKY_INCLUDES: &[(&str, &str)] = &[
    ATMOSPHERE,
    CONSTANTS,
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

const CAPTURE_ATMOSPHERE_INCLUDES: &[(&str, &str)] =
    &[ATMOSPHERE, CONSTANTS, SKY_LUMINANCE, CUBE_FACE];

const CAPTURE_SH_INCLUDES: &[(&str, &str)] = &[CONSTANTS, CUBE_FACE, SH_L2];

const CAPTURE_CUBEMAP_INCLUDES: &[(&str, &str)] = &[
    (
        "shaders/sky/rotation.wgsl",
        include_str!("../../../shaders/sky/rotation.wgsl"),
    ),
    CONSTANTS,
    CUBE_FACE,
];

const AERIAL_INCLUDES: &[(&str, &str)] = &[
    ATMOSPHERE,
    CONSTANTS,
    SKY_LUMINANCE,
    (
        "shaders/public/render/camera.wgsl",
        include_str!("../../../shaders/public/render/camera.wgsl"),
    ),
    (
        "shaders/common/view_ray.wgsl",
        include_str!("../../../shaders/common/view_ray.wgsl"),
    ),
    (
        "shaders/common/screen_uv.wgsl",
        include_str!("../../../shaders/common/screen_uv.wgsl"),
    ),
];

const CLOUD_INCLUDES: &[(&str, &str)] = &[
    (
        "shaders/clouds/history.wgsl",
        include_str!("../../../shaders/clouds/history.wgsl"),
    ),
    (
        "shaders/clouds/reconstruct.wgsl",
        include_str!("../../../shaders/clouds/reconstruct.wgsl"),
    ),
    (
        "shaders/clouds/interval.wgsl",
        include_str!("../../../shaders/clouds/interval.wgsl"),
    ),
    FULLSCREEN,
    (
        "shaders/clouds/ray.wgsl",
        include_str!("../../../shaders/clouds/ray.wgsl"),
    ),
    CUBE_FACE,
    SH_L2,
    ATMOSPHERE,
    CONSTANTS,
    (
        "shaders/clouds/march.wgsl",
        include_str!("../../../shaders/clouds/march.wgsl"),
    ),
    (
        "shaders/public/render/camera.wgsl",
        include_str!("../../../shaders/public/render/camera.wgsl"),
    ),
    (
        "shaders/common/view_ray.wgsl",
        include_str!("../../../shaders/common/view_ray.wgsl"),
    ),
    (
        "shaders/common/screen_uv.wgsl",
        include_str!("../../../shaders/common/screen_uv.wgsl"),
    ),
];

const CLOUD_SHADOW_INCLUDES: &[(&str, &str)] = &[
    (
        "shaders/clouds/interval.wgsl",
        include_str!("../../../shaders/clouds/interval.wgsl"),
    ),
    ATMOSPHERE,
    CONSTANTS,
    SH_L2,
    (
        "shaders/clouds/march.wgsl",
        include_str!("../../../shaders/clouds/march.wgsl"),
    ),
    (
        "shaders/light/cloud_shadow_types.wgsl",
        include_str!("../../../shaders/light/cloud_shadow_types.wgsl"),
    ),
];

pub const VARIANT_SETS: &[ShaderVariantSet] = &[
    ShaderVariantSet {
        name: "cloud_resolve",
        root_path: "shaders/clouds/resolve.wgsl",
        root_source: include_str!("../../../shaders/clouds/resolve.wgsl"),
        includes: CLOUD_INCLUDES,
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "cloud_shadow_cache",
        root_path: "shaders/clouds/shadow.wgsl",
        root_source: include_str!("../../../shaders/clouds/shadow.wgsl"),
        includes: CLOUD_SHADOW_INCLUDES,
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "cloud_capture",
        root_path: "shaders/clouds/capture.wgsl",
        root_source: include_str!("../../../shaders/clouds/capture.wgsl"),
        includes: CLOUD_INCLUDES,
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "cloud_view",
        root_path: "shaders/clouds/view.wgsl",
        root_source: include_str!("../../../shaders/clouds/view.wgsl"),
        includes: CLOUD_INCLUDES,
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "cloud_composite",
        root_path: "shaders/clouds/composite.wgsl",
        root_source: include_str!("../../../shaders/clouds/composite.wgsl"),
        includes: CLOUD_INCLUDES,
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "sky_aerial_volume",
        root_path: "shaders/sky/aerial_volume.wgsl",
        root_source: include_str!("../../../shaders/sky/aerial_volume.wgsl"),
        includes: AERIAL_INCLUDES,
        define_sets: &[&[]],
    },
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
        includes: SKY_VIEW_INCLUDES,
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "physical_sky",
        root_path: "shaders/sky/physical_sky.wgsl",
        root_source: include_str!("../../../shaders/sky/physical_sky.wgsl"),
        includes: PHYSICAL_SKY_INCLUDES,
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "sky_capture_atmosphere",
        root_path: "shaders/sky/capture_atmosphere.wgsl",
        root_source: include_str!("../../../shaders/sky/capture_atmosphere.wgsl"),
        includes: CAPTURE_ATMOSPHERE_INCLUDES,
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "sky_capture_cubemap",
        root_path: "shaders/sky/capture_cubemap.wgsl",
        root_source: include_str!("../../../shaders/sky/capture_cubemap.wgsl"),
        includes: CAPTURE_CUBEMAP_INCLUDES,
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "sky_capture_sh",
        root_path: "shaders/sky/capture_sh.wgsl",
        root_source: include_str!("../../../shaders/sky/capture_sh.wgsl"),
        includes: CAPTURE_SH_INCLUDES,
        define_sets: &[&[]],
    },
];
