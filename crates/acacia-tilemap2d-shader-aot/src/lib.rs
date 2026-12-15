//! The tilemap package's shader groups for player bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[
    ShaderGroup {
        name: "acacia-tilemap",
        requires: &[&["acacia-tilemap"]],
        sets: acacia_tilemap::TILEMAP_DISPLAY_SHADER_VARIANTS,
    },
    // A lit 2D pass draws tiles among the lit sprites.
    ShaderGroup {
        name: "acacia-tilemap/light2d",
        requires: &[&["acacia-tilemap"], &["acacia-lighting2d"]],
        sets: acacia_tilemap::TILEMAP_LIT_SHADER_VARIANTS,
    },
];

pub fn register(registry: &mut ShaderRegistry) {
    registry
        .registries
        .push(("acacia-tilemap", acacia_tilemap::TILEMAP_SHADER_VARIANTS));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
