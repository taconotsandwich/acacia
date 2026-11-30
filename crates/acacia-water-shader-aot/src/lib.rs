//! The water package's shader groups for player bakes, and the wave and
//! surface shader registry they draw from.

#![forbid(unsafe_code)]

use acacia_shader::ShaderVariantSet;
use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[ShaderGroup {
    name: "acacia-water",
    requires: &[&["acacia-water"]],
    sets: VARIANT_SETS,
}];

pub fn register(registry: &mut ShaderRegistry) {
    registry.registries.push(("acacia-water", VARIANT_SETS));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}

pub const VARIANT_SETS: &[ShaderVariantSet] = &[
    ShaderVariantSet {
        name: "water_cascades",
        root_path: "shaders/water/cascades.wgsl",
        root_source: include_str!("../../../shaders/water/cascades.wgsl"),
        includes: &[],
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "water_scene",
        root_path: "shaders/water/scene.wgsl",
        root_source: include_str!("../../../shaders/water/scene.wgsl"),
        includes: &[],
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "water_surface",
        root_path: "shaders/water/surface.wgsl",
        root_source: include_str!("../../../shaders/water/surface.wgsl"),
        includes: &[
            (
                "shaders/water/displacement.wgsl",
                include_str!("../../../shaders/water/displacement.wgsl"),
            ),
            (
                "shaders/common/motion.wgsl",
                include_str!("../../../shaders/common/motion.wgsl"),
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
            (
                "shaders/public/render/environment.wgsl",
                include_str!("../../../shaders/public/render/environment.wgsl"),
            ),
            (
                "shaders/light/data.wgsl",
                include_str!("../../../shaders/light/data.wgsl"),
            ),
        ],
        define_sets: &[&[], &["HAS_MOTION"]],
    },
];
