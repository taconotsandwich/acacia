use acacia_binary::Table;
use acacia_ecs::World;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, SamplerCache, TextureStore};
use acacia_light3d::shadow::{ShadowConfig, ShadowFilter, ShadowQuality, ShadowUniformBuffer};
use acacia_material::{DefaultMaterialBindGroups, MaterialBindGroupStore, ShadowDepthPipelineRes};
use acacia_render::config::settings::{
    setting_f32_in_range, setting_non_negative_f32, setting_positive_f32, setting_u32, setting_u32_at_least,
    setting_u32_in_range,
};
use acacia_render::{AcaciaRendererConfig, RenderTargetSettings};
use acacia_render3d::{IndirectDrawBuffer, indirect_draw_config_from_settings};
use acacia_rendering_ffi::gpu_resources::{GpuResourcesMask, RemovedGpuResources};
use acacia_rendering_ffi::render_pipeline::{PipelineApply, PipelinePrepareError};
use acacia_shader::ShaderVariantCache;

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
    let shadow_depth_pipeline = {
        let mut gpu_resources = RemovedGpuResources::take(
            world,
            GpuResourcesMask::new()
                .with_gpu(true)
                .with_buffers(true)
                .with_bind_groups(true),
        );
        ShadowDepthPipelineRes::new(
            gpu_resources.gpu.as_ref().expect("gpu device checked"),
            &shaders,
            gpu_resources.buffers.as_mut().expect("buffer store checked"),
            gpu_resources.bind_groups.as_ref().expect("bind group store checked"),
            model_bg_layout,
            shadow_config,
        )
    };
    let shadow_depth_pipeline =
        shadow_depth_pipeline.unwrap_or_else(|error| panic!("shadow pipeline rejected baked shader packages: {error}"));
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

    let init = {
        let mut gpu_resources = RemovedGpuResources::take(
            world,
            GpuResourcesMask::new()
                .with_gpu(true)
                .with_buffers(true)
                .with_textures(true)
                .with_bind_groups(true)
                .with_samplers(true),
        );
        acacia_material::init_gpu_pipeline_resources(
            gpu_resources.gpu.as_ref().expect("gpu device checked"),
            &shaders,
            gpu_resources.buffers.as_mut().expect("buffer store checked"),
            gpu_resources.textures.as_mut().expect("texture store checked"),
            gpu_resources.bind_groups.as_mut().expect("bind group store checked"),
            gpu_resources.samplers.as_mut().expect("sampler cache checked"),
            acacia_material::GpuPipelineConfig {
                shadow: &shadow_config,
                target: target_settings,
            },
        )
    };

    let init = init.unwrap_or_else(|error| panic!("material pipelines rejected baked shader packages: {error}"));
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
    world.insert_resource(init.lighting_group);
    world.insert_resource(init.pbr_pipeline);
    world.insert_resource(init.stylized_pipeline);
    world.insert_resource(init.deferred_lighting_pipeline);
    world.insert_resource(init.shadow_depth_pipeline);
    world.insert_resource(MaterialBindGroupStore::new());
    world.insert_resource(default_materials);
}

pub(crate) fn prepare(config: &AcaciaRendererConfig) -> Result<PipelineApply, PipelinePrepareError> {
    let shadow_config = match config
        .features
        .iter()
        .find(|feature| feature.id == "acacia::shadow")
    {
        Some(feature) => {
            let shadow_config =
                shadow_config_from_settings(&feature.settings).map_err(PipelinePrepareError::InvalidSetting)?;
            feature.enabled.then_some(shadow_config)
        }
        None => None,
    };
    let indirect_draw_config = config
        .features
        .iter()
        .find(|feature| feature.id == "acacia::indirect_draw" && feature.enabled)
        .map(|feature| {
            indirect_draw_config_from_settings(&feature.settings)
                .map_err(|error| PipelinePrepareError::InvalidSetting(error.to_string()))
        })
        .transpose()?;

    Ok(Box::new(move |world| {
        if let Some(shadow_config) = shadow_config {
            rebuild_shadow_depth_pipeline(world, &shadow_config);
            world.insert_resource(shadow_config);
        } else {
            world.remove_resource::<ShadowConfig>();
        }
        if let Some(indirect_config) = indirect_draw_config {
            if let Some(indirect) = world.get_resource_mut::<IndirectDrawBuffer>() {
                indirect.set_config(indirect_config);
            } else {
                world.insert_resource(IndirectDrawBuffer::with_config(indirect_config));
            }
        } else {
            world.remove_resource::<IndirectDrawBuffer>();
        }
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        rebuild_material_pipeline_resources(world, &target_settings);
    }))
}

fn shadow_config_from_settings(settings: &Table) -> Result<ShadowConfig, String> {
    let quality = shadow_quality_from_settings(settings)?;
    let defaults = shadow_quality_defaults(quality);
    let filter = match setting_u32(settings, "filter", defaults.filter as u32).map_err(|error| error.to_string())? {
        0 => ShadowFilter::Hard,
        1 => ShadowFilter::Pcf,
        2 => ShadowFilter::Pcss,
        value => {
            return Err(format!(
                "setting \"filter\" must be 0 (Hard), 1 (Pcf), or 2 (Pcss), got {value}"
            ));
        }
    };
    (|| {
        Ok::<_, acacia_render::RenderSettingError>(ShadowConfig {
            quality,
            cascade_count: setting_u32_in_range(
                settings,
                "cascade_count",
                defaults.cascade_count,
                1,
                acacia_light3d::shadow::MAX_CASCADES as u32,
            )?,
            atlas_size: setting_u32_at_least(settings, "atlas_size", defaults.atlas_size, 1)?,
            max_distance: setting_positive_f32(settings, "max_distance", defaults.max_distance)?,
            depth_bias: setting_non_negative_f32(settings, "depth_bias", defaults.depth_bias)?,
            slope_bias: setting_non_negative_f32(settings, "slope_bias", defaults.slope_bias)?,
            normal_bias: setting_non_negative_f32(settings, "normal_bias", defaults.normal_bias)?,
            filter,
            cascade_split_lambda: setting_f32_in_range(
                settings,
                "cascade_split_lambda",
                defaults.cascade_split_lambda,
                0.0,
                1.0,
            )?,
        })
    })()
    .map_err(|error| error.to_string())
}

fn shadow_quality_from_settings(settings: &Table) -> Result<ShadowQuality, String> {
    match setting_u32(settings, "quality", 1).map_err(|error| error.to_string())? {
        0 => Ok(ShadowQuality::Low),
        1 => Ok(ShadowQuality::Medium),
        2 => Ok(ShadowQuality::High),
        3 => Ok(ShadowQuality::Ultra),
        value => Err(format!(
            "setting \"quality\" must be 0 (Low), 1 (Medium), 2 (High), or 3 (Ultra), got {value}"
        )),
    }
}

fn shadow_quality_defaults(quality: ShadowQuality) -> ShadowConfig {
    let mut config = ShadowConfig {
        quality,
        ..ShadowConfig::default()
    };
    match quality {
        ShadowQuality::Low => {
            config.cascade_count = 1;
            config.atlas_size = 1024;
            config.max_distance = 250.0;
        }
        ShadowQuality::Medium => {}
        ShadowQuality::High => {
            config.cascade_count = 3;
            config.atlas_size = 4096;
            config.max_distance = 1500.0;
        }
        ShadowQuality::Ultra => {
            config.cascade_count = 4;
            config.atlas_size = 8192;
            config.max_distance = 2500.0;
        }
    }
    config
}

#[cfg(test)]
use acacia_rendering_ffi::render_pipeline::{
    acacia_render_pipeline_apply_config, acacia_render_pipeline_get_feature_count,
    acacia_render_pipeline_get_feature_enabled, acacia_render_pipeline_get_feature_id,
    acacia_render_pipeline_get_feature_name, acacia_render_pipeline_set_feature_enabled,
};

#[cfg(test)]
#[path = "tests/render_pipeline/mod.rs"]
mod tests;
