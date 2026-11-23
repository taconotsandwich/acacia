use super::*;
use crate::retarget::PipelineTarget;
use crate::surface_programs::{SurfaceProgram, SurfacePrograms};
use acacia_shader::{ShaderError, ShaderLibrary};
use std::sync::Arc;

mod family;
pub use family::UnlitProgramPipelines;

/// Unlit pass layouts and program families for one render target.
pub struct UnlitPipelineRes {
    gpu: GpuDevice,
    builtin: Arc<UnlitProgramPipelines>,
    programs: SurfacePrograms<UnlitProgramPipelines>,
    pub camera_bg_layout: GpuBindGroupLayoutId,
    pub media_camera_bg_layout: GpuBindGroupLayoutId,
    pub model_bg_layout: GpuBindGroupLayoutId,
    pub material_bg_layout: GpuBindGroupLayoutId,
    pub empty_bg: acacia_gpu::api::BindGroup,
    pub gpu_driven_instance_bgl: acacia_gpu::api::BindGroupLayout,
    pub bindless_textures_bgl: Option<acacia_gpu::api::BindGroupLayout>,
    pub target: PipelineTarget,
}

impl Resource for UnlitPipelineRes {}

impl UnlitPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &mut BindGroupStore,
        camera_layouts: [GpuBindGroupLayoutId; 2],
        model_bg_layout: GpuBindGroupLayoutId,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let material = UnlitMaterial::bind_group_layout(gpu, bind_groups);
        Self::build(
            gpu,
            shaders,
            bind_groups,
            camera_layouts,
            model_bg_layout,
            material,
            target_settings,
        )
    }

    fn build(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        camera_layouts: [GpuBindGroupLayoutId; 2],
        model: GpuBindGroupLayoutId,
        material: GpuBindGroupLayoutId,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let programs = SurfacePrograms::default();
        let builtin = programs.get_or_build(gpu, shaders, "unlit_forward", material, 1, || {
            UnlitProgramPipelines::build(
                gpu,
                shaders,
                bind_groups,
                camera_layouts,
                model,
                target_settings,
                SurfaceProgram {
                    name: "unlit_forward",
                    material,
                    sampled_textures: 1,
                },
            )
        })?;
        Ok(Self {
            gpu: gpu.clone(),
            camera_bg_layout: builtin.camera_bg_layout,
            media_camera_bg_layout: builtin.media_camera_bg_layout,
            model_bg_layout: builtin.model_bg_layout,
            material_bg_layout: builtin.material_bg_layout,
            empty_bg: builtin.empty_bg.clone(),
            gpu_driven_instance_bgl: builtin.gpu_driven_instance_bgl.clone(),
            bindless_textures_bgl: builtin.bindless_textures_bgl.clone(),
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
        let camera = [self.camera_bg_layout, self.media_camera_bg_layout];
        let (model, material) = (self.model_bg_layout, self.material_bg_layout);
        drop(self);
        Self::build(gpu, shaders, bind_groups, camera, model, material, target_settings)
    }

    /// Authored programs use the default and GPU-driven instance variants.
    /// Only the built-in program participates in the bindless material registry.
    pub fn program(
        &self,
        shaders: &ShaderLibrary,
        bind_groups: &BindGroupStore,
        program: &str,
        material: GpuBindGroupLayoutId,
    ) -> Result<Arc<UnlitProgramPipelines>, ShaderError> {
        self.programs
            .get_or_build(&self.gpu, shaders, program, material, 1, || {
                UnlitProgramPipelines::build(
                    &self.gpu,
                    shaders,
                    bind_groups,
                    [self.camera_bg_layout, self.media_camera_bg_layout],
                    self.model_bg_layout,
                    &RenderTargetSettings {
                        hdr_format: self.target.hdr_format,
                        depth_format: self.target.depth_format,
                        sample_count: self.target.sample_count,
                        ..Default::default()
                    },
                    SurfaceProgram {
                        name: program,
                        material,
                        sampled_textures: 1,
                    },
                )
            })
    }

    pub fn pipeline_for(
        &self,
        alpha_mode: AlphaMode,
        double_sided: bool,
    ) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        self.builtin.pipeline_for(alpha_mode, double_sided)
    }

    pub fn gpu_driven_pipeline(&self) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
        self.builtin.gpu_driven_pipeline()
    }

    pub fn bindless_pipeline(&self) -> Result<Option<acacia_gpu::api::RenderPipeline>, acacia_gpu::GpuError> {
        self.builtin.bindless_pipeline()
    }

    pub fn supports_bindless(&self) -> bool {
        self.builtin.supports_bindless()
    }
}
