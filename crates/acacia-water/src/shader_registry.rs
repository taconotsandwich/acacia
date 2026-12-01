//! Static shader variant registry for acacia-water.
//!
//! Declares every authored wave cascade and water surface WGSL module together
//! with its includes and define sets for AOT validation and backend
//! compilation.

use acacia_shader::ShaderVariantSet;

const VARIANT_SETS: &[ShaderVariantSet] = &[
    ShaderVariantSet {
        name: "water_cascades",
        root_path: "shaders/water/cascades.wgsl",
        root_source: include_str!(concat!(env!("OUT_DIR"), "/shaders/water/cascades.wgsl")),
        includes: &[],
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "water_scene",
        root_path: "shaders/water/scene.wgsl",
        root_source: include_str!(concat!(env!("OUT_DIR"), "/shaders/water/scene.wgsl")),
        includes: &[],
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "water_surface",
        root_path: "shaders/water/surface.wgsl",
        root_source: include_str!(concat!(env!("OUT_DIR"), "/shaders/water/surface.wgsl")),
        includes: &[
            (
                "shaders/water/displacement.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/water/displacement.wgsl")),
            ),
            (
                "shaders/common/motion.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/motion.wgsl")),
            ),
            (
                "shaders/common/uniforms.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/uniforms.wgsl")),
            ),
            (
                "shaders/public/render/camera.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/public/render/camera.wgsl")),
            ),
            (
                "shaders/common/math.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/math.wgsl")),
            ),
            (
                "shaders/common/constants.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl")),
            ),
            (
                "shaders/common/screen_uv.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/screen_uv.wgsl")),
            ),
            (
                "shaders/common/fullscreen.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/fullscreen.wgsl")),
            ),
            (
                "shaders/pbr/brdf.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/brdf.wgsl")),
            ),
            (
                "shaders/light/types.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/light/types.wgsl")),
            ),
            (
                "shaders/public/render/environment.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/public/render/environment.wgsl")),
            ),
            (
                "shaders/light/data.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/light/data.wgsl")),
            ),
        ],
        define_sets: &[&[], &["HAS_MOTION"]],
    },
];

#[must_use]
pub const fn variant_sets() -> &'static [ShaderVariantSet] {
    VARIANT_SETS
}
