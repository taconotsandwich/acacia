//! The environment package's shader groups for player bakes.

#![forbid(unsafe_code)]

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[ShaderGroup {
    name: "acacia-environment",
    requires: &[&["acacia-environment3d"]],
    sets: acacia_environment::shader_registry::variant_sets(),
}];

pub fn register(registry: &mut ShaderRegistry) {
    registry.registries.push((
        "acacia-environment",
        acacia_environment::shader_registry::variant_sets(),
    ));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
