//! The rendering package's shader groups for player bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[
    ShaderGroup {
        name: "acacia-render/shared",
        requires: &[&["acacia-rendering"]],
        sets: acacia_render::shader_registry::SHARED_VARIANT_SETS,
    },
    // The immediate-mode debug shader lives in acacia-render; only the 3D
    // render path draws it.
    ShaderGroup {
        name: "acacia-render/render3d",
        requires: &[&["acacia-rendering3d"]],
        sets: acacia_render::shader_registry::RENDER3D_VARIANT_SETS,
    },
];

pub fn register(registry: &mut ShaderRegistry) {
    registry.registries.push((
        "acacia-render",
        acacia_render::shader_registry::VARIANT_SETS,
    ));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
