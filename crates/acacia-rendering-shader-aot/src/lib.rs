//! The rendering package's shader groups for player bakes.

#![forbid(unsafe_code)]

mod material_instance;
mod material_shader;
mod project;
mod surfaces;

pub use material_instance::MaterialInstanceCompileError;
pub use material_shader::MaterialShaderCompileError;
pub use project::{
    CompiledAssetOutput, PreviousCompiledMaterial, PreviousCompiledShader, PreviousFailedInput,
    PreviousProjectMaterialState, ProjectMaterialCompileOutput, ProjectMaterialCompileRequest,
    ProjectMaterialCompileStats, ProjectMaterialInput, ProjectShaderInput, compile_project_materials,
    project_material_compiler_stamp,
};
pub use surfaces::SurfaceShaderContracts;

pub fn compile_material_instance_descriptor(
    descriptor: &acacia_render::material::MaterialInstanceDescriptor,
    shader_id: acacia_core::AssetId,
    shader: &acacia_render::material::MaterialShader,
) -> Result<acacia_render::material::MaterialInstance, MaterialInstanceCompileError> {
    material_instance::compile(descriptor, shader_id, shader)
}

pub fn compile_material_shader_descriptor(
    descriptor: &acacia_render::material::MaterialShaderDescriptor,
    shader: &acacia_shader_aot::ProjectShaderSource,
    imports: &std::collections::BTreeMap<String, String>,
) -> Result<acacia_render::material::MaterialShader, MaterialShaderCompileError> {
    material_shader::compile(descriptor, shader, imports)
}

#[cfg(test)]
mod tests;

use acacia_shader_groups::{ShaderGroup, ShaderRegistry};

pub const SHADER_GROUPS: &[ShaderGroup] = &[ShaderGroup {
    name: "acacia-render/shared",
    requires: &[&["acacia-rendering"]],
    sets: acacia_render::shader_registry::SHARED_VARIANT_SETS,
}];

pub fn register(registry: &mut ShaderRegistry) {
    registry
        .registries
        .push(("acacia-render", acacia_render::shader_registry::VARIANT_SETS));
    registry.groups.extend_from_slice(SHADER_GROUPS);
}
