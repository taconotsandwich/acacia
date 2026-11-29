//! The 3D terrain package's shader groups for player bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[ShaderGroup {
    name: "acacia-terrain3d",
    requires: &[&["acacia-terrain3d"]],
    sets: acacia_terrain::TERRAIN_SHADER_VARIANTS,
}];

pub fn register(registry: &mut ShaderRegistry) {
    registry
        .registries
        .push(("acacia-terrain3d", acacia_terrain::TERRAIN_SHADER_VARIANTS));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
