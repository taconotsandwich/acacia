mod field;
mod gpu;
mod history;
pub(crate) mod inputs;
mod params;
mod temporal;
mod weather;

use std::sync::Arc;

use acacia_ecs::{GlobalTransform3D, Resource, World};
use acacia_gpu::{api::BindGroup, GpuDevice, GpuDeviceId};
use acacia_material::PipelineTarget;
use acacia_render::{
    camera::CurrentRenderCameraOutput, CurrentRenderCamera, EnvironmentEffects, RenderGraph,
    RenderTargetSettings,
};
use acacia_render3d::{CloudQuality, SceneCameraBuffer};
use acacia_shader::{ShaderError, ShaderVariantCache};

use field::prepare_field;
pub(crate) use field::{field_for_query, selected_clouds, CloudField, CloudKey, CloudQuery};
use gpu::CloudGpu;
pub(crate) use params::GpuClouds;
use weather::CloudWeather;

pub(crate) const TRANSPORT: &str = "cloud_transport";
pub(crate) const BACKGROUND: &str = "cloud_background";
pub(crate) const DEPTH: &str = "cloud_depth";
pub(crate) const METADATA: &str = "cloud_metadata";

#[derive(Default)]
pub(crate) struct CloudRender {
    device: Option<GpuDeviceId>,
    gpu: Option<Arc<CloudGpu>>,
    prepared: Option<PreparedCloudView>,
    weather: CloudWeather,
}

impl Resource for CloudRender {}

pub(crate) fn prepare(world: &mut World) {
    let Some(mut state) = world.remove_resource::<CloudRender>() else {
        return;
    };
    state.prepared = None;
    match prepare_view(world, &mut state) {
        Ok(prepared) => state.prepared = prepared,
        Err(error) => tracing::warn!("Cloud view preparation failed: {error}"),
    }
    world.insert_resource(state);
}

fn prepare_view(
    world: &mut World,
    state: &mut CloudRender,
) -> Result<Option<PreparedCloudView>, ShaderError> {
    let Some(output) = world.get_resource::<CurrentRenderCameraOutput>() else {
        return Ok(None);
    };
    if !output
        .environment_effects
        .contains(EnvironmentEffects::CLOUDS)
    {
        return Ok(None);
    }
    let pre_exposure = output.pre_exposure;
    let capture = output.capture;
    drop(output);
    let camera = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|camera| camera.entity);
    if camera
        .and_then(|entity| world.get_component::<GlobalTransform3D>(entity))
        .is_none()
    {
        return Ok(None);
    }
    let query = CloudQuery::View(
        world
            .get_resource::<acacia_render::CurrentRenderZones>()
            .map(|zones| *zones),
    );
    let Some(field) = prepare_field(world, state, query, pre_exposure)? else {
        return Ok(None);
    };
    let gpu = world.resource::<GpuDevice>();
    let Some(library) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| cache.library().clone())
    else {
        return Ok(None);
    };
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let sky = crate::environment_capture::cloud_sky(world).or_else(|| {
        world
            .get_resource::<acacia_light3d::EnvironmentLighting>()
            .map(|lighting| lighting.sh.clone())
    });
    if state
        .gpu
        .as_ref()
        .is_none_or(|gpu| gpu.target != PipelineTarget::of(&settings))
    {
        state.gpu = Some(Arc::new(CloudGpu::new(&gpu, &library, &settings)?));
    }
    let inputs = state.gpu.as_ref().unwrap().inputs.prepare(
        &gpu,
        &field.key.params,
        &field.noise,
        &field.weather,
        sky.as_ref(),
    )?;
    let sky = crate::environment_capture::cloud_sky_key(world)
        .map(history::CloudSkyKey::Captured)
        .or_else(|| {
            world
                .get_resource::<acacia_light3d::EnvironmentLighting>()
                .map(|lighting| history::CloudSkyKey::External(lighting.version))
        })
        .unwrap_or(history::CloudSkyKey::Empty);
    let (time, delta) = world
        .get_resource::<acacia_app::Time>()
        .map_or((0.0, 0.0), |time| (time.total_secs(), time.delta_secs()));
    Ok(Some(PreparedCloudView {
        attempt: Arc::new(history::CloudAttempt::default()),
        inputs,
        noise: field.noise,
        physical: field.physical,
        weather: field.key.weather,
        sky,
        wind: field.wind,
        time,
        delta,
        pre_exposure,
        capture,
    }))
}

pub(crate) fn capture_field(world: &mut World) -> Option<CloudField> {
    match field_for_query(world, CloudQuery::EnvironmentOrigin, 1.0) {
        Ok(field) => field,
        Err(error) => {
            tracing::warn!("Cloud capture field preparation failed: {error}");
            None
        }
    }
}

pub(crate) fn build_march(graph: &mut RenderGraph, world: &World, quality: CloudQuality) {
    let resolution_scale = quality.resolution_scale();
    let Some(state) = world.get_resource::<CloudRender>() else {
        return;
    };
    let (Some(gpu), Some(prepared), Some(camera)) = (
        &state.gpu,
        &state.prepared,
        world.get_resource::<SceneCameraBuffer>(),
    ) else {
        return;
    };
    let temporal =
        match temporal::TemporalPass::prepare(graph, world, prepared, quality, gpu.target) {
            Ok(temporal) => Arc::new(temporal),
            Err(error) => {
                tracing::error!("Cloud history preparation failed: {error}");
                return;
            }
        };
    let resolve = Arc::clone(&temporal);
    let gpu = Arc::clone(gpu);
    let inputs = prepared.inputs.clone();
    let camera = camera.0;
    graph.add_compute_pass("cloud_march", |builder| {
        builder.read("depth");
        // Forward opaque draws can update an existing depth attachment.
        // Their HDR writer chain orders this depth sample after those draws.
        if builder.has_resource("hdr") {
            builder.read("hdr");
        }
        if temporal.previous.is_some() {
            for name in temporal::PREVIOUS {
                builder.read(name);
            }
        }
        for name in [TRANSPORT, BACKGROUND] {
            builder.write_color_scaled_matching(
                name,
                acacia_gpu::api::TextureFormat::Rgba16Float,
                "depth",
                resolution_scale,
            );
        }
        for name in [DEPTH, METADATA] {
            builder.write_color_scaled_matching(
                name,
                acacia_gpu::api::TextureFormat::Rgba32Float,
                "depth",
                resolution_scale,
            );
        }
        builder.set_compute_execute(move |context, resources| {
            let result = gpu.march(context.pass(), resources, camera, &inputs, &temporal);
            temporal.attempt.finish(history::CloudStage::March, &result);
            if let Err(error) = result {
                tracing::error!("Cloud march failed: {error}");
            }
        });
    });
    resolve.add_resolve(graph, &state, camera);
}

pub(crate) fn build_composite(graph: &mut RenderGraph, world: &World) {
    if !graph.has_resource(TRANSPORT) {
        return;
    }
    let Some((gpu, attempt)) = world.get_resource::<CloudRender>().and_then(|state| {
        Some((
            state.gpu.clone()?,
            Arc::clone(&state.prepared.as_ref()?.attempt),
        ))
    }) else {
        return;
    };
    let Some(camera) = world
        .get_resource::<SceneCameraBuffer>()
        .map(|camera| camera.0)
    else {
        return;
    };
    let fields = if graph.has_resource(history::FIELDS[0]) {
        history::FIELDS
    } else {
        temporal::RAW
    };
    let needs_resolve = fields == history::FIELDS;
    graph.add_pass("cloud_composite", |builder| {
        for name in fields.into_iter().chain(["depth"]) {
            builder.read(name);
        }
        if gpu.target.sample_count > 1 {
            builder.read_depth("depth");
        }
        builder.write_color("hdr", gpu.target.hdr_format);
        builder.set_execute(move |context, resources| {
            if !attempt.ready(needs_resolve) {
                return;
            }
            let result = gpu.composite(context.pass(), resources, camera, fields);
            attempt.finish(history::CloudStage::Composite, &result);
            if let Err(error) = result {
                tracing::error!("Cloud composite failed: {error}");
            }
        });
    });
}

fn select_clouds(world: &mut World, capture: bool) -> Option<VolumetricClouds> {
    let mut selected: Option<(Entity, VolumetricClouds)> = None;
    world.query_each::<(Entity, &VolumetricClouds), Active, ()>(|(entity, clouds)| {
        if clouds.validate().is_ok() && selected.as_ref().is_none_or(|(lowest, _)| entity < *lowest)
        {
            selected = Some((entity, clouds.clone()));
        }
    });
    let (_, clouds) = selected?;
    let clouds = if capture {
        crate::cloud_zone::at_point(world, &clouds, glam::Vec3::ZERO, u32::MAX)
    } else {
        crate::cloud_zone::for_view(world, &clouds)
    };
    (clouds.coverage > 0.0 && clouds.extinction > 0.0).then_some(clouds)
}

#[cfg(test)]
#[path = "tests/cloud_zone/mod.rs"]
mod zone_tests;
