use acacia_ecs::World;
#[cfg(feature = "acacia-rendering3d")]
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, SamplerCache, TextureStore};
#[cfg(feature = "acacia-rendering3d")]
use acacia_light3d::shadow::{ShadowConfig, ShadowUniformBuffer};
#[cfg(feature = "acacia-rendering3d")]
use acacia_material::{
    DefaultMaterialBindGroups, MaterialBindGroupStore, ShadowDepthPipelineRes, SkyboxCubemapConfig,
};
use acacia_render::RenderPipeline;
#[cfg(feature = "acacia-rendering3d")]
use acacia_render::RenderTargetSettings;
#[cfg(feature = "acacia-rendering3d")]
use acacia_render3d::IndirectDrawBuffer;
use acacia_scripting_core::StatusCode;
#[cfg(feature = "acacia-rendering3d")]
use acacia_shader::ShaderVariantCache;

use super::builder::{is_native_feature, BuiltPipeline};

#[cfg(feature = "acacia-rendering3d")]
fn rebuild_shadow_depth_pipeline(world: &mut World, shadow_config: &ShadowConfig) {
    let Some(model_bg_layout) = world
        .get_resource::<ShadowDepthPipelineRes>()
        .map(|pipeline| pipeline.model_bg_layout)
    else {
        return;
    };

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<ShaderVariantCache>().is_none()
    {
        return;
    }

    let shaders = world
        .get_resource::<ShaderVariantCache>()
        .expect("shader cache presence checked")
        .library()
        .clone();
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let bind_groups = world.remove_resource::<BindGroupStore>().unwrap();

    let shadow_depth_pipeline = ShadowDepthPipelineRes::new(
        &gpu,
        &shaders,
        &mut buffers,
        &bind_groups,
        model_bg_layout,
        shadow_config,
    );

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
    let shadow_depth_pipeline = shadow_depth_pipeline
        .unwrap_or_else(|error| panic!("shadow pipeline rejected baked shader packages: {error}"));
    let shadow_uniform_handle = shadow_depth_pipeline.shadow_uniform_buffer;
    world.insert_resource(shadow_depth_pipeline);
    world.insert_resource(ShadowUniformBuffer {
        buffer: shadow_uniform_handle,
    });
}

#[cfg(feature = "acacia-rendering3d")]
fn rebuild_material_pipeline_resources(world: &mut World, target_settings: &RenderTargetSettings) {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<SamplerCache>().is_none()
        || world.get_resource::<ShaderVariantCache>().is_none()
    {
        return;
    }

    let shadow_config = world
        .get_resource::<ShadowConfig>()
        .map(|config| config.clone())
        .unwrap_or_default();
    let shaders = world
        .get_resource::<ShaderVariantCache>()
        .expect("shader cache presence checked")
        .library()
        .clone();

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let mut samplers = world.remove_resource::<SamplerCache>().unwrap();

    let init = acacia_material::init_gpu_pipeline_resources(
        &gpu,
        &shaders,
        &mut buffers,
        &mut textures,
        &mut bind_groups,
        &mut samplers,
        acacia_material::GpuPipelineConfig {
            shadow: &shadow_config,
            target: target_settings,
        },
    );
    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(textures);
    world.insert_resource(bind_groups);
    world.insert_resource(samplers);

    let init = init.unwrap_or_else(|error| {
        panic!("material pipelines rejected baked shader packages: {error}")
    });
    let default_materials = DefaultMaterialBindGroups {
        unlit: init.default_material_bg,
        lit: init.default_lit_material_bg,
        pbr: init.default_pbr_material_bg,
        stylized: init.default_stylized_material_bg,
        unlit_layout: init.material_bg_layout,
        lit_layout: init.lit_material_bg_layout,
        pbr_layout: init.pbr_material_bg_layout,
        stylized_layout: init.stylized_material_bg_layout,
        model_layout: init.model_bg_layout,
        white_texture: init.white_fallback_texture,
        material_sampler: init.material_sampler,
    };

    world.insert_resource(init.camera_ub);
    world.insert_resource(init.unlit_pipeline);
    world.insert_resource(init.lit_pipeline);
    world.insert_resource(init.draw_lists);
    world.insert_resource(init.light_buffer);
    world.insert_resource(init.instance_gpu_buffer);
    world.insert_resource(init.pbr_pipeline);
    world.insert_resource(init.stylized_pipeline);
    world.insert_resource(init.deferred_lighting_pipeline);
    world.insert_resource(init.shadow_depth_pipeline);
    world.insert_resource(MaterialBindGroupStore::new());
    world.insert_resource(default_materials);
}

pub(super) fn apply_built_pipeline(world: &mut World, built: BuiltPipeline) -> StatusCode {
    // Shadows, indirect draw, the skybox cubemap, and the material pipeline
    // rebuild are all 3D-only concerns; a render2d-only build carries none of
    // those resource types and swaps the pipeline alone.
    #[cfg(feature = "acacia-rendering3d")]
    if let Some(shadow_config) = built.shadow_config {
        rebuild_shadow_depth_pipeline(world, &shadow_config);
        world.insert_resource(shadow_config);
    } else {
        world.remove_resource::<ShadowConfig>();
    }
    #[cfg(feature = "acacia-rendering3d")]
    if let Some(indirect_config) = built.indirect_draw_config {
        if let Some(indirect) = world.get_resource_mut::<IndirectDrawBuffer>() {
            indirect.set_config(indirect_config);
        } else {
            world.insert_resource(IndirectDrawBuffer::with_config(indirect_config));
        }
    } else {
        world.remove_resource::<IndirectDrawBuffer>();
    }
    // The cubemap itself is built by the load_skybox_cubemap PreRender
    // system, which also tears the skybox down when the config goes away.
    #[cfg(feature = "acacia-rendering3d")]
    if let Some(skybox_config) = built.skybox_config {
        world.insert_resource(skybox_config);
    } else {
        world.remove_resource::<SkyboxCubemapConfig>();
    }
    #[cfg(feature = "acacia-rendering3d")]
    {
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        rebuild_material_pipeline_resources(world, &target_settings);
    }
    // The config vocabulary only covers the built-in features; anything
    // a plugin registered directly (terrain, tilemap, ...) would be
    // silently dropped by the wholesale replace, so carry those entries
    // over in their original relative order.
    let mut pipeline = built.pipeline;
    if let Some(previous) = world.remove_resource::<RenderPipeline>() {
        for (feature, enabled) in previous.into_features() {
            if !is_native_feature(feature.id()) {
                pipeline.add_feature_enabled(feature, enabled);
            }
        }
    }
    world.insert_resource(pipeline);
    StatusCode::Ok
}
