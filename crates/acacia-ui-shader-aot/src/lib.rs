//! The UI package's shader groups for player bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[ShaderGroup {
    name: "acacia-ui-paint",
    requires: &[&["acacia-ui"]],
    sets: acacia_ui_paint::shader_registry::VARIANT_SETS,
}];

pub fn register(registry: &mut ShaderRegistry) {
    registry.registries.push((
        "acacia-ui-paint",
        acacia_ui_paint::shader_registry::VARIANT_SETS,
    ));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
