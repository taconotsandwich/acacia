//! The 3D terrain package's shader groups for player bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::ShaderGroup;

pub const SHADER_GROUPS: &[ShaderGroup] = &[ShaderGroup {
    name: "acacia-terrain3d",
    requires: &[&["acacia-terrain3d"]],
    sets: acacia_terrain::TERRAIN_SHADER_VARIANTS,
}];
