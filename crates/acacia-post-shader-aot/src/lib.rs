//! The post-processing package's shader groups for player bakes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[
    ShaderGroup {
        name: "acacia-post/shared",
        requires: &[&["acacia-post"]],
        sets: acacia_post::shader_registry::SHARED_VARIANT_SETS,
    },
    // The depth-consuming passes live in acacia-post; only the 3D render
    // path draws them.
    ShaderGroup {
        name: "acacia-post/post3d",
        requires: &[&["acacia-rendering3d"]],
        sets: acacia_post::shader_registry::POST3D_VARIANT_SETS,
    },
];

pub fn register(registry: &mut ShaderRegistry) {
    registry
        .registries
        .push(("acacia-post", acacia_post::shader_registry::VARIANT_SETS));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
