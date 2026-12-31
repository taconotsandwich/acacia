use acacia_render::material::{
    MATERIAL_ALPHA_CUTOFF_FIELD, MATERIAL_DOUBLE_SIDED_FIELD, MaterialShaderRender, MaterialShaderRenderDescriptor,
    MaterialSystemUniforms,
};

use super::{
    MaterialShaderCompileError, PreparedVariant,
    properties::{material_uniform, scalar},
};

pub(super) fn compile_render(
    descriptor: &MaterialShaderRenderDescriptor,
    prepared: &PreparedVariant,
    material_group: u32,
) -> Result<MaterialShaderRender, MaterialShaderCompileError> {
    let (ty, _) =
        material_uniform(prepared, material_group)?.ok_or(MaterialShaderCompileError::MissingSurfaceUniform)?;
    let naga::TypeInner::Struct { members, .. } = &prepared.module.types[ty].inner else {
        return Err(MaterialShaderCompileError::MaterialUniformNotStruct);
    };
    let field = |name: &str, kind| {
        let member = members
            .iter()
            .find(|member| member.name.as_deref() == Some(name))
            .ok_or_else(|| MaterialShaderCompileError::MissingSystemField { name: name.to_owned() })?;
        if !scalar(&prepared.module.types[member.ty].inner, kind) {
            return Err(MaterialShaderCompileError::WrongSystemFieldType { name: name.to_owned() });
        }
        Ok(member.offset)
    };
    let system_uniforms = MaterialSystemUniforms {
        alpha_cutoff_offset: field(MATERIAL_ALPHA_CUTOFF_FIELD, naga::ScalarKind::Float)?,
        double_sided_offset: field(MATERIAL_DOUBLE_SIDED_FIELD, naga::ScalarKind::Uint)?,
    };
    match descriptor {
        MaterialShaderRenderDescriptor::Pbr { lobes } => Ok(MaterialShaderRender::Pbr {
            lobes: *lobes,
            system_uniforms,
        }),
        MaterialShaderRenderDescriptor::Unlit => Ok(MaterialShaderRender::Unlit { system_uniforms }),
        MaterialShaderRenderDescriptor::Passes { .. } => unreachable!(),
    }
}
