use acacia_gpu::{
    BindGroupStore, BufferStore, GpuBindGroupId, GpuBindGroupLayoutId, GpuDevice, GpuSamplerId, GpuTextureId,
    SamplerCache, TextureStore,
};
use acacia_light3d::shadow::ShadowConfig;
use acacia_render::RenderTargetSettings;
use acacia_shader::{ShaderError, ShaderLibrary};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::DrawLists;
use crate::light_buffer::LightBuffer3D;
use crate::lighting_group::LightingGroup;
use crate::lit::{LitMaterial, LitPipelineRes};
use crate::material::ForwardPipelineLayouts;
use crate::pbr::{DeferredLightingPipelineRes, PbrMaterial, PbrPipelineRes};
use crate::shadow_feature::ShadowDepthPipelineRes;
use crate::stylized::{StylizedMaterial, StylizedPipelineRes};
use crate::unlit::{UnlitMaterial, UnlitPipelineRes, create_white_fallback_texture};

/// Result of GPU pipeline resource initialization.
/// Contains resources to be inserted into the ECS World and layout/bind-group
/// handles the editor needs for its render cache.
pub struct GpuPipelineInit {
    // Pipeline resources (insert into World)
    pub camera_ub: CameraUniformBuffer,
    pub unlit_pipeline: UnlitPipelineRes,
    pub lit_pipeline: LitPipelineRes,
    pub draw_lists: DrawLists,
    pub light_buffer: LightBuffer3D,
    pub lighting_group: LightingGroup,
    pub pbr_pipeline: PbrPipelineRes,
    pub stylized_pipeline: StylizedPipelineRes,
    pub deferred_lighting_pipeline: DeferredLightingPipelineRes,
    pub shadow_depth_pipeline: ShadowDepthPipelineRes,
    // Layout handles (for the editor's render cache)
    pub model_bg_layout: GpuBindGroupLayoutId,
    pub empty_bg_layout: GpuBindGroupLayoutId,
    pub empty_bg: GpuBindGroupId,
    pub material_bg_layout: GpuBindGroupLayoutId,
    pub lit_material_bg_layout: GpuBindGroupLayoutId,
    pub default_material_bg: GpuBindGroupId,
    pub default_lit_material_bg: GpuBindGroupId,
    pub fallback_material_bg: GpuBindGroupId,
    pub white_fallback_texture: GpuTextureId,
    pub material_sampler: GpuSamplerId,
    pub pbr_material_bg_layout: GpuBindGroupLayoutId,
    pub default_pbr_material_bg: GpuBindGroupId,
    pub stylized_material_bg_layout: GpuBindGroupLayoutId,
    pub default_stylized_material_bg: GpuBindGroupId,
}

/// Render configuration shared by every pipeline built in
/// [`init_gpu_pipeline_resources`]: the shadow settings and the render-target
/// format settings. Grouped so the initializer keeps a small argument list.
#[derive(Clone, Copy)]
pub struct GpuPipelineConfig<'a> {
    pub shadow: &'a ShadowConfig,
    pub target: &'a RenderTargetSettings,
}

/// Create all GPU pipeline resources needed for the PBR rendering pipeline.
///
/// This is the single source of truth for pipeline initialization. Called by
/// the editor when initializing its render stores.
pub fn init_gpu_pipeline_resources(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    buffers: &mut BufferStore,
    textures: &mut TextureStore,
    bind_groups: &mut BindGroupStore,
    samplers: &mut SamplerCache,
    config: GpuPipelineConfig,
) -> Result<GpuPipelineInit, ShaderError> {
    let camera_ub = CameraUniformBuffer::new(gpu, buffers, bind_groups);
    let model_bg_layout = acacia_render3d::create_instance_table_layout(gpu, bind_groups);
    let empty_bg_layout = bind_groups.create_layout(
        gpu,
        &acacia_rhi::BindGroupLayoutDescriptor {
            label: Some("shared_empty_bind_group_layout".to_owned()),
            entries: Vec::new(),
        },
    );
    let empty_bg = bind_groups.create_group(gpu, empty_bg_layout, &[], buffers, textures, samplers)?;
    let unlit_pipeline = UnlitPipelineRes::new(
        gpu,
        shaders,
        bind_groups,
        [camera_ub.layout, camera_ub.media.layout],
        model_bg_layout,
        config.target,
    )?;

    let material_bg_layout = unlit_pipeline.material_bg_layout;

    let white_fallback_texture = create_white_fallback_texture(gpu, textures);
    let material_sampler = samplers.get_or_create(
        gpu,
        &acacia_rhi::SamplerDescriptor {
            label: Some("material_sampler".into()),
            mag_filter: acacia_core::FilterMode::Linear,
            min_filter: acacia_core::FilterMode::Linear,
            mipmap_filter: acacia_core::FilterMode::Linear,
            ..Default::default()
        },
    );

    let default_mat = UnlitMaterial::default();
    let (_, default_material_bg) = default_mat.create_bind_group(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        material_bg_layout,
        white_fallback_texture,
        material_sampler,
    );

    let default_lit_mat = LitMaterial::default();

    let fallback_mat = UnlitMaterial {
        base_color: acacia_core::Color::new(1.0, 0.0, 1.0, 1.0),
        ..Default::default()
    };
    let (_, fallback_material_bg) = fallback_mat.create_bind_group(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        material_bg_layout,
        white_fallback_texture,
        material_sampler,
    );

    // PBR pipeline resources
    let light_buffer = LightBuffer3D::new(gpu, buffers, bind_groups);
    let lighting_group = LightingGroup::new(gpu, shaders, bind_groups)?;
    let forward_layouts = ForwardPipelineLayouts {
        media_camera_bg_layout: camera_ub.media.layout,
        camera_bg_layout: camera_ub.layout,
        lighting: lighting_group.layouts,
        model_bg_layout,
    };
    let lit_pipeline = LitPipelineRes::new(gpu, shaders, bind_groups, forward_layouts, config.target)?;
    let (_, default_lit_material_bg) = default_lit_mat.create_bind_group(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        lit_pipeline.material_bg_layout,
        white_fallback_texture,
        material_sampler,
    );
    let pbr_pipeline = PbrPipelineRes::new(gpu, shaders, bind_groups, forward_layouts, config.target)?;
    let deferred_lighting_pipeline =
        DeferredLightingPipelineRes::new(gpu, shaders, bind_groups, forward_layouts, config.target)?;
    let shadow_depth_pipeline =
        ShadowDepthPipelineRes::new(gpu, shaders, buffers, bind_groups, model_bg_layout, config.shadow)?;

    // Default PBR material bind group
    let pbr_material_bg_layout = pbr_pipeline.material_bg_layout;
    let pbr_uniforms = PbrMaterial::uniforms_from_params([1.0, 1.0, 1.0, 1.0], 0.0, 0.5, 0.0);
    let (_, default_pbr_material_bg) = PbrMaterial::create_bind_group_raw(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        pbr_material_bg_layout,
        &pbr_uniforms,
        white_fallback_texture,
        material_sampler,
    );
    let lit_material_bg_layout = lit_pipeline.material_bg_layout;
    let stylized_pipeline = StylizedPipelineRes::new(gpu, shaders, bind_groups, forward_layouts, config.target)?;
    let stylized_material_bg_layout = stylized_pipeline.material_bg_layout;
    let default_stylized_mat = StylizedMaterial::default();
    let (_, default_stylized_material_bg) = default_stylized_mat.create_bind_group(
        gpu,
        buffers,
        bind_groups,
        textures,
        samplers,
        stylized_material_bg_layout,
        white_fallback_texture,
        material_sampler,
    );

    Ok(GpuPipelineInit {
        camera_ub,
        unlit_pipeline,
        lit_pipeline,
        draw_lists: DrawLists::new(),
        light_buffer,
        lighting_group,
        pbr_pipeline,
        stylized_pipeline,
        deferred_lighting_pipeline,
        shadow_depth_pipeline,
        model_bg_layout,
        empty_bg_layout,
        empty_bg,
        material_bg_layout,
        lit_material_bg_layout,
        default_material_bg,
        default_lit_material_bg,
        fallback_material_bg,
        white_fallback_texture,
        material_sampler,
        pbr_material_bg_layout,
        default_pbr_material_bg,
        stylized_material_bg_layout,
        default_stylized_material_bg,
    })
}
