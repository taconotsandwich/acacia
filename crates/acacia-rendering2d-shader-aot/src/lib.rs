//! The 2D rendering package's shader groups for player bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::ShaderGroup;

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
