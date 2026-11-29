//! The 2D lighting package's shader groups for player bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[ShaderGroup {
    name: "acacia-lighting2d",
    requires: &[&["acacia-lighting2d"]],
    sets: acacia_light2d::shader_registry::VARIANT_SETS,
}];

pub fn register(registry: &mut ShaderRegistry) {
    registry.registries.push((
        "acacia-lighting2d",
        acacia_light2d::shader_registry::VARIANT_SETS,
    ));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
