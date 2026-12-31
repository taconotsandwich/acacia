use super::*;
use crate::draw::DrawShader;
use crate::lighting_group::{LightingLayouts, LightingVariant};
use crate::retarget::PipelineTarget;
use crate::surface_programs::{SurfaceProgram, SurfacePrograms};
use acacia_shader::{ShaderError, ShaderLibrary};
use std::sync::Arc;

pub(super) mod family;
pub use family::PbrProgramPipelines;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PbrPass {
    GBuffer,
    Transparent,
    ForwardOpaque,
    ForwardTransmissive,
    DepthNormal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PbrVariantKey {
    pub pass: PbrPass,
    pub crossfade: bool,
    pub double_sided: bool,
}

/// PBR pass layouts and program families for one render target.
pub struct PbrPipelineRes {
    gpu: GpuDevice,
    builtin: Arc<PbrProgramPipelines>,
    programs: SurfacePrograms<PbrProgramPipelines>,
    pub camera_bg_layout: GpuBindGroupLayoutId,
    pub media_camera_bg_layout: GpuBindGroupLayoutId,
    pub lighting: LightingLayouts,
    /// The non-cookie lighting group the forward transparent pipelines bind.
    pub forward_lighting: LightingVariant,
    /// The non-cookie lighting group the forward opaque pipelines bind.
    pub opaque_lighting: LightingVariant,
    /// The non-cookie lighting group the transmissive pipelines bind.
    pub transmissive_lighting: LightingVariant,
    /// Cookie-enabled lighting variants used when light cookies are active.
    pub forward_cookie_lighting: LightingVariant,
    pub opaque_cookie_lighting: LightingVariant,
    pub transmissive_cookie_lighting: LightingVariant,
    pub model_bg_layout: GpuBindGroupLayoutId,
    pub material_bg_layout: GpuBindGroupLayoutId,
    pub scene_color_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub empty_bg: acacia_gpu::api::BindGroup,
    pub target: PipelineTarget,
}

impl Resource for PbrPipelineRes {}

impl PbrPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &mut BindGroupStore,
        layouts: ForwardPipelineLayouts,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let material = PbrMaterial::bind_group_layout(gpu, bind_groups);
        Self::build(gpu, shaders, bind_groups, layouts, material, target_settings)
    }

    fn build(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        layouts: ForwardPipelineLayouts,
        material: GpuBindGroupLayoutId,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let programs = SurfacePrograms::default();
        let builtin = programs.get_or_build(gpu, shaders, "pbr_gbuffer", material, 10, || {
            PbrProgramPipelines::build(
                gpu,
                shaders,
                bind_groups,
                layouts,
                target_settings,
                SurfaceProgram {
                    name: "pbr_gbuffer",
                    material,
                    sampled_textures: 10,
                },
            )
        })?;
        Ok(Self {
            gpu: gpu.clone(),
            camera_bg_layout: builtin.camera_bg_layout,
            media_camera_bg_layout: builtin.media_camera_bg_layout,
            lighting: builtin.lighting,
            forward_lighting: builtin.forward_lighting,
            opaque_lighting: builtin.opaque_lighting,
            transmissive_lighting: builtin.transmissive_lighting,
            forward_cookie_lighting: builtin.forward_cookie_lighting,
            opaque_cookie_lighting: builtin.opaque_cookie_lighting,
            transmissive_cookie_lighting: builtin.transmissive_cookie_lighting,
            model_bg_layout: builtin.model_bg_layout,
            material_bg_layout: builtin.material_bg_layout,
            scene_color_bg_layout: builtin.scene_color_bg_layout.clone(),
            empty_bg: builtin.empty_bg.clone(),
            target: builtin.target,
            builtin,
            programs,
        })
    }

    pub fn retargeted(
        self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let layouts = self.layouts();
        let material = self.material_bg_layout;
        drop(self);
        Self::build(gpu, shaders, bind_groups, layouts, material, target_settings)
    }

    fn layouts(&self) -> ForwardPipelineLayouts {
        ForwardPipelineLayouts {
            camera_bg_layout: self.camera_bg_layout,
            media_camera_bg_layout: self.media_camera_bg_layout,
            lighting: self.lighting,
            model_bg_layout: self.model_bg_layout,
        }
    }

    /// Select a packaged surface program and its material layout before pass lookup.
    /// The returned snapshot also supplies the per-program lighting selection.
    pub fn program(
        &self,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        program: &str,
        material: GpuBindGroupLayoutId,
        sampled_textures: u32,
    ) -> Result<Arc<PbrProgramPipelines>, ShaderError> {
        self.programs
            .get_or_build(&self.gpu, shaders, program, material, sampled_textures, || {
                PbrProgramPipelines::build(
                    &self.gpu,
                    shaders,
                    bind_groups,
                    self.layouts(),
                    &RenderTargetSettings {
                        hdr_format: self.target.hdr_format,
                        depth_format: self.target.depth_format,
                        sample_count: self.target.sample_count,
                        ..Default::default()
                    },
                    SurfaceProgram {
                        name: program,
                        material,
                        sampled_textures,
                    },
                )
            })
    }

    /// The built-in PBR material's program.
    pub fn builtin(&self) -> &PbrProgramPipelines {
        &self.builtin
    }

    /// The program a draw requests its PBR variants from.
    pub fn family<'a>(&'a self, shader: &'a DrawShader) -> Result<&'a PbrProgramPipelines, acacia_gpu::GpuError> {
        match shader {
            DrawShader::Builtin => Ok(&self.builtin),
            DrawShader::Pbr(family) => Ok(family),
            DrawShader::Unlit(_) => Err(acacia_gpu::GpuError::Command(
                "a PBR pass received an unlit surface program".into(),
            )),
        }
    }

    /// Select a draw's pipeline for `key`, and the lighting group its
    /// program's layout binds at group 1 in that pass.
    pub fn lookup(&self, shader: &DrawShader, key: PbrVariantKey) -> Result<PbrSelection, acacia_gpu::GpuError> {
        self.lookup_for(shader, key, false)
    }

    pub fn lookup_for(
        &self,
        shader: &DrawShader,
        key: PbrVariantKey,
        cookies_active: bool,
    ) -> Result<PbrSelection, acacia_gpu::GpuError> {
        let family = self.family(shader)?;
        Ok(PbrSelection {
            pipeline: family.lookup_for(key, cookies_active)?,
            lighting: family.lighting(key.pass, cookies_active),
        })
    }
}

/// A PBR pipeline and the lighting variant its layout takes at group 1;
/// `None` for the passes that bind the empty scene group.
#[derive(Clone, Debug, PartialEq)]
pub struct PbrSelection {
    pub pipeline: acacia_gpu::api::RenderPipeline,
    pub lighting: Option<LightingVariant>,
}
