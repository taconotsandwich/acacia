use acacia_ecs::World;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, SamplerCache, TextureStore};
use acacia_material::{
    DefaultMaterialBindGroups, MaterialBindGroupStore, ShadowDepthPipelineRes, SkyboxCubemapConfig,
};
use acacia_render::shadow::{ShadowConfig, ShadowUniformBuffer};
use acacia_render::{IndirectDrawBuffer, PipelineConfig, RenderPipeline, RenderTargetSettings};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::StatusCode;

use super::builder::{build_pipeline_from_config, is_initial_native_feature};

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
    {
        return;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let bind_groups = world.remove_resource::<BindGroupStore>().unwrap();

    let shadow_depth_pipeline = ShadowDepthPipelineRes::new(
        &gpu,
        &mut buffers,
        &bind_groups,
        model_bg_layout,
        shadow_config,
    );

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
    let shadow_uniform_handle = shadow_depth_pipeline.shadow_uniform_buffer;
    world.insert_resource(shadow_depth_pipeline);
    world.insert_resource(ShadowUniformBuffer {
        buffer: shadow_uniform_handle,
    });
}

fn rebuild_material_pipeline_resources(world: &mut World, target_settings: &RenderTargetSettings) {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<SamplerCache>().is_none()
    {
        return;
    }

    let shadow_config = world
        .get_resource::<ShadowConfig>()
        .cloned()
        .unwrap_or_default();

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let mut samplers = world.remove_resource::<SamplerCache>().unwrap();

    let init = acacia_material::init_gpu_pipeline_resources(
        &gpu,
        &mut buffers,
        &mut textures,
        &mut bind_groups,
        &mut samplers,
        &shadow_config,
        target_settings,
    );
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

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(textures);
    world.insert_resource(bind_groups);
    world.insert_resource(samplers);
    world.insert_resource(init.camera_ub);
    world.insert_resource(init.unlit_pipeline);
    world.insert_resource(init.lit_pipeline);
    world.insert_resource(init.fullscreen_pipeline);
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

/// Replace the native render pipeline from a TOML `PipelineConfig`.
///
/// # Safety
///
/// `config_ptr` must point to `config_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_pipeline_apply_config(
    config_ptr: *const u8,
    config_len: i32,
) -> StatusCode {
    if config_ptr.is_null() || config_len < 0 {
        set_last_error("invalid render pipeline config pointer or length");
        return StatusCode::InvalidArgument;
    }

    let config_str = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(config_ptr, config_len as usize)
    }) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("render pipeline config is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let config = match PipelineConfig::from_toml(config_str) {
        Ok(config) => config,
        Err(err) => {
            set_last_error(&format!("invalid render pipeline config: {err}"));
            return StatusCode::InvalidArgument;
        }
    };

    let built = match build_pipeline_from_config(&config) {
        Ok(built) => built,
        Err(err) => {
            set_last_error(&err);
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        if let Some(shadow_config) = built.shadow_config {
            rebuild_shadow_depth_pipeline(world, &shadow_config);
            world.insert_resource(shadow_config);
        } else {
            world.remove_resource::<ShadowConfig>();
        }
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
        if let Some(skybox_config) = built.skybox_config {
            world.insert_resource(skybox_config);
        } else {
            world.remove_resource::<SkyboxCubemapConfig>();
        }
        rebuild_material_pipeline_resources(world, &built.target_settings);
        world.insert_resource(built.target_settings);
        // The config vocabulary only covers the built-in features; anything
        // a plugin registered directly (terrain, tilemap, ...) would be
        // silently dropped by the wholesale replace, so carry those entries
        // over in their original relative order.
        let mut pipeline = built.pipeline;
        if let Some(previous) = world.remove_resource::<RenderPipeline>() {
            for (feature, enabled) in previous.into_features() {
                if !is_initial_native_feature(feature.id()) {
                    pipeline.add_feature_enabled(feature, enabled);
                }
            }
        }
        world.insert_resource(pipeline);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
