//! The 2D terrain package's shader groups for player bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::ShaderGroup;

pub const SHADER_GROUPS: &[ShaderGroup] = &[ShaderGroup {
    name: "acacia-terrain2d",
    requires: &[&["acacia-terrain2d"]],
    sets: acacia_terrain::terrain2d::SHAPE_SHADER_VARIANTS,
}];
