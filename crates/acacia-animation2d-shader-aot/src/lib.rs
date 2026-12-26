//! The 2D animation package's skeletal shader groups for player and editor bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[
    ShaderGroup {
        name: "acacia-animation2d",
        requires: &[&["acacia-animation2d"]],
        sets: acacia_animation2d::SKELETON2D_DISPLAY_SHADER_VARIANTS,
    },
    // A lit 2D pass draws deformed skeletons with tangent-space normals among the lit sprites.
    ShaderGroup {
        name: "acacia-animation2d/light2d",
        requires: &[&["acacia-animation2d"], &["acacia-lighting2d"]],
        sets: acacia_animation2d::SKELETON2D_LIT_SHADER_VARIANTS,
    },
];

pub fn register(registry: &mut ShaderRegistry) {
    registry
        .registries
        .push(("acacia-animation2d", acacia_animation2d::SKELETON2D_SHADER_VARIANTS));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
