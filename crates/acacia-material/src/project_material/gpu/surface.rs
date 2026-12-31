//! Authored surface materials draw through the engine's PBR and unlit passes.
//! Each frame resolves one packaged program per surface shader, against the
//! shader's material layout, and routes each of its materials by the same
//! pass rules the built-in materials use.

use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_gpu::BindGroupStore;
use acacia_render3d::MaterialId;
use acacia_shader::ShaderLibrary;

use crate::draw::DrawShader;
use crate::material::MaterialPassInfo;
use crate::pbr::PbrPipelineRes;
use crate::unlit::UnlitPipelineRes;
use acacia_render::material::MaterialShaderRender;

use super::{AuthoredMaterialAsset, AuthoredMaterialGpuStore};

/// How an authored surface material enters the engine's passes: the program
/// its draws request variants from, its pass routing, and its cull mode.
#[derive(Clone, Debug)]
pub struct AuthoredSurfaceDraw {
    pub shader: DrawShader,
    pub info: MaterialPassInfo,
    pub double_sided: bool,
}

/// The programs resolved this frame, one per surface shader.
#[derive(Default)]
pub(super) struct FramePrograms(HashMap<AssetId, Result<DrawShader, String>>);

impl AuthoredMaterialGpuStore {
    /// Route a prepared surface material through its shader's program this
    /// frame. Explicit-pass materials keep their own pipelines.
    pub(super) fn route_surface(
        &mut self,
        world: &World,
        programs: &mut FramePrograms,
        material_id: MaterialId,
        asset: &AuthoredMaterialAsset,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
    ) -> Result<(), String> {
        let state = acacia_render::engine::material_instance_surface(&asset.instance).unwrap_or_default();
        let Some(info) = MaterialPassInfo::for_authored(&asset.shader.render, state) else {
            return Ok(());
        };
        let shader_id = asset.shader_id();
        let Some(layout) = self.shaders.get(&shader_id).map(|entry| entry.layout) else {
            return Err("surface material has no prepared shader layout".into());
        };
        let program = programs
            .0
            .entry(shader_id)
            .or_insert_with(|| surface_program(world, asset, layout, shaders, bind_groups))
            .clone();
        let Some(entry) = self.materials.get_mut(&material_id) else {
            return Err("surface material has no prepared bind group".into());
        };
        let program = program.inspect_err(|_| entry.material.surface = None)?;
        entry.material.surface = Some(AuthoredSurfaceDraw {
            shader: program,
            info,
            double_sided: state.double_sided,
        });
        Ok(())
    }
}

fn surface_program(
    world: &World,
    asset: &AuthoredMaterialAsset,
    layout: acacia_gpu::GpuBindGroupLayoutId,
    shaders: &ShaderLibrary,
    bind_groups: &BindGroupStore,
) -> Result<DrawShader, String> {
    let program = acacia_shader::engine::shader_key(&asset.shader_asset).shader.as_str();
    match &asset.shader.render {
        MaterialShaderRender::Pbr { .. } => {
            let res = world
                .get_resource::<PbrPipelineRes>()
                .ok_or("PBR pass resources are not initialized")?;
            let sampled = asset
                .shader
                .properties
                .iter()
                .filter(|property| property.texture.is_some())
                .count();
            res.program(shaders, bind_groups, program, layout, sampled as u32)
                .map(DrawShader::Pbr)
                .map_err(|error| error.to_string())
        }
        MaterialShaderRender::Unlit { .. } => {
            let res = world
                .get_resource::<UnlitPipelineRes>()
                .ok_or("unlit pass resources are not initialized")?;
            res.program(shaders, bind_groups, program, layout)
                .map(DrawShader::Unlit)
                .map_err(|error| error.to_string())
        }
        MaterialShaderRender::Passes { .. } => Err("an explicit-pass shader has no surface program".into()),
    }
}
