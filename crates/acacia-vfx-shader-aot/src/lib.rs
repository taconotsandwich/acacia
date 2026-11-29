//! The particle packages' shader group for player bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

// Either particle package draws with every particle shader: acacia-vfx
// serves both, and neither package requires the other.
pub const SHADER_GROUPS: &[ShaderGroup] = &[ShaderGroup {
    name: "acacia-vfx",
    requires: &[&["acacia-particles2d", "acacia-particles3d"]],
    sets: acacia_vfx::unstable::SHADER_VARIANT_SETS,
}];

pub fn register(registry: &mut ShaderRegistry) {
    registry
        .registries
        .push(("acacia-vfx", acacia_vfx::unstable::SHADER_VARIANT_SETS));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
