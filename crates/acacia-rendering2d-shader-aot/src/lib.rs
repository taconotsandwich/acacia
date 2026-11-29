//! The 2D rendering package's shader groups for player bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[
    ShaderGroup {
        name: "acacia-render2d",
        requires: &[&["acacia-rendering2d"]],
        sets: acacia_render2d::SPRITE_SHADER_VARIANTS,
    },
    // The lit sprite shader lives in acacia-render2d; 2D lighting draws it.
    ShaderGroup {
        name: "acacia-render2d/light2d",
        requires: &[&["acacia-lighting2d"]],
        sets: acacia_render2d::SPRITE_LIT_SHADER_VARIANTS,
    },
];

pub fn register(registry: &mut ShaderRegistry) {
    registry
        .registries
        .push(("acacia-render2d", acacia_render2d::RENDER2D_SHADER_VARIANTS));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
