#![forbid(unsafe_code)]

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

mod material_instance;
mod material_shader;

pub mod subsurface;

pub fn compile_material_instance_descriptor(
    descriptor: &acacia_material::MaterialInstanceDescriptor,
    shader_id: acacia_core::AssetId,
    shader: &acacia_material::MaterialShader,
) -> Result<acacia_material::MaterialInstance, String> {
    material_instance::compile(descriptor, shader_id, shader)
}

pub fn compile_material_shader_descriptor(
    descriptor: &acacia_material::MaterialShaderDescriptor,
    shader: &acacia_shader_aot::ProjectShaderSource,
    imports: &std::collections::BTreeMap<String, String>,
) -> Result<acacia_material::MaterialShader, String> {
    material_shader::compile(descriptor, shader, imports)
}

pub const SHADER_GROUPS: &[ShaderGroup] = &[
    ShaderGroup {
        name: "acacia-render3d",
        requires: &[&["acacia-rendering3d"]],
        sets: acacia_render3d::shader_registry::VARIANT_SETS,
    },
    ShaderGroup {
        name: "acacia-light3d",
        requires: &[&["acacia-rendering3d"]],
        sets: acacia_light3d::shader_registry::VARIANT_SETS,
    },
    ShaderGroup {
        name: "acacia-line",
        requires: &[&["acacia-rendering3d"]],
        sets: acacia_line::shader_registry::VARIANT_SETS,
    },
    ShaderGroup {
        name: "acacia-material/render3d",
        requires: &[&["acacia-rendering3d"]],
        sets: acacia_material::shader_registry::RENDER3D_VARIANT_SETS,
    },
];

pub fn register(registry: &mut ShaderRegistry) {
    registry.registries.extend_from_slice(&[
        (
            "acacia-light3d",
            acacia_light3d::shader_registry::VARIANT_SETS,
        ),
        ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
        ("acacia-material", acacia_material::SHADER_VARIANT_SETS),
        (
            "acacia-render3d",
            acacia_render3d::shader_registry::VARIANT_SETS,
        ),
    ]);
    registry.groups.extend_from_slice(SHADER_GROUPS);
}

#[cfg(test)]
mod tests;
