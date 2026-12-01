//! The rendering package's shader groups for player bakes.

#![forbid(unsafe_code)]

mod material_instance;
mod material_shader;

pub fn compile_material_instance_descriptor(
    descriptor: &acacia_render::material::MaterialInstanceDescriptor,
    shader_id: acacia_core::AssetId,
    shader: &acacia_render::material::MaterialShader,
) -> Result<acacia_render::material::MaterialInstance, String> {
    material_instance::compile(descriptor, shader_id, shader)
}

pub fn compile_material_shader_descriptor(
    descriptor: &acacia_render::material::MaterialShaderDescriptor,
    shader: &acacia_shader_aot::ProjectShaderSource,
    imports: &std::collections::BTreeMap<String, String>,
) -> Result<acacia_render::material::MaterialShader, String> {
    material_shader::compile(descriptor, shader, imports)
}

#[cfg(test)]
mod tests;

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[
    ShaderGroup {
        name: "acacia-render/shared",
        requires: &[&["acacia-rendering"]],
        sets: acacia_render::shader_registry::SHARED_VARIANT_SETS,
    },
    // The immediate-mode debug shader lives in acacia-render; only the 3D
    // render path draws it.
    ShaderGroup {
        name: "acacia-render/render3d",
        requires: &[&["acacia-rendering3d"]],
        sets: acacia_render::shader_registry::RENDER3D_VARIANT_SETS,
    },
];

pub fn register(registry: &mut ShaderRegistry) {
    registry
        .registries
        .push(("acacia-render", acacia_render::shader_registry::VARIANT_SETS));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
