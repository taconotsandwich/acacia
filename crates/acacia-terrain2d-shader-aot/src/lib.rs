//! The 2D terrain package's shader groups for player bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[ShaderGroup {
    name: "acacia-terrain2d",
    requires: &[&["acacia-terrain2d"]],
    sets: acacia_terrain::terrain2d::SHAPE_SHADER_VARIANTS,
}];

pub fn register(registry: &mut ShaderRegistry) {
    registry.registries.push((
        "acacia-terrain2d",
        acacia_terrain::terrain2d::SHAPE_SHADER_VARIANTS,
    ));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
