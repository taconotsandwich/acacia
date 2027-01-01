//! The rendering package's shader groups for player bakes.

#![forbid(unsafe_code)]

mod declared_inputs;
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

/// The project source `shader` with the properties and samplers of
/// `descriptor` declared, as the shader compiler takes it.
pub fn declare_material_inputs(
    descriptor: &acacia_render::material::MaterialShaderDescriptor,
    shader: &acacia_shader_aot::ProjectShaderSource,
    imports: &std::collections::BTreeMap<String, String>,
) -> Result<acacia_shader_aot::ProjectShaderSource, MaterialShaderCompileError> {
    declared_inputs::declare_inputs(shader, &declared_inputs::material_inputs(descriptor)?, imports)
}

/// Compile `descriptor` against the project source `shader`, which reads its
/// properties and samplers by name and declares none of them.
pub fn compile_material_shader_descriptor(
    descriptor: &acacia_render::material::MaterialShaderDescriptor,
    shader: &acacia_shader_aot::ProjectShaderSource,
    imports: &std::collections::BTreeMap<String, String>,
) -> Result<acacia_render::material::MaterialShader, MaterialShaderCompileError> {
    let inputs = declared_inputs::material_inputs(descriptor)?;
    let declared = declared_inputs::declare_inputs(shader, &inputs, imports)?;
    material_shader::compile(descriptor, &declared, &inputs, imports)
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
