mod gpu;
pub(crate) mod inputs;
mod params;
mod weather;

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform3D, Resource, World};
use acacia_gpu::{
    api::{BindGroup, Texture, TextureView},
    GpuDevice, GpuDeviceId, TextureHandle, TextureStore,
};
use acacia_material::PipelineTarget;
use acacia_render::{
    camera::CurrentRenderCameraOutput, CurrentRenderCamera, EnvironmentEffects, RenderGraph,
    RenderTargetSettings,
};
use acacia_render3d::SceneCameraBuffer;
use acacia_shader::{ShaderError, ShaderVariantCache};

use crate::cloud_noise_upload::CloudNoiseState;
use crate::{Atmosphere, VolumetricClouds};
use gpu::CloudGpu;
use params::GpuClouds;
use weather::CloudWeather;

pub(crate) const TRANSPORT: &str = "cloud_transport";
pub(crate) const BACKGROUND: &str = "cloud_background";
pub(crate) const DEPTH: &str = "cloud_depth";

#[derive(Default)]
pub(crate) struct CloudRender {
    device: Option<GpuDeviceId>,
    gpu: Option<Arc<CloudGpu>>,
    inputs: Option<BindGroup>,
    weather: CloudWeather,
}

impl Resource for CloudRender {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CloudKey {
    pub params: GpuClouds,
    pub weather: TextureHandle,
}

pub(crate) struct CloudField {
    pub key: CloudKey,
    pub noise: [Texture; 2],
    pub weather: TextureView,
}

pub(crate) fn prepare(world: &mut World) {
    let Some(mut state) = world.remove_resource::<CloudRender>() else {
        return;
    };
    state.inputs = None;
    match prepare_view(world, &mut state) {
        Ok(inputs) => state.inputs = inputs,
        Err(error) => tracing::warn!("Cloud view preparation failed: {error}"),
    }
    world.insert_resource(state);
}

fn prepare_view(
    world: &mut World,
    state: &mut CloudRender,
) -> Result<Option<BindGroup>, ShaderError> {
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
    let atmosphere = crate::atmosphere_luts::view_atmosphere(world);
    let Some(field) = prepare_field(world, state, atmosphere.as_ref(), pre_exposure) else {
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
    Ok(Some(state.gpu.as_ref().unwrap().inputs.prepare(
        &gpu,
        &field.key.params,
        &field.noise,
        &field.weather,
        sky.as_ref(),
    )?))
}

fn prepare_field(
    world: &mut World,
    state: &mut CloudRender,
    atmosphere: Option<&Atmosphere>,
    pre_exposure: f32,
) -> Option<CloudField> {
    let mut selected: Option<(Entity, VolumetricClouds)> = None;
    world.query_each::<(Entity, &VolumetricClouds), Active, ()>(|(entity, clouds)| {
        if clouds.validate().is_ok() && selected.as_ref().is_none_or(|(lowest, _)| entity < *lowest)
        {
            selected = Some((entity, clouds.clone()));
        }
    });
    let (_, clouds) =
        selected.filter(|(_, clouds)| clouds.coverage > 0.0 && clouds.extinction > 0.0)?;
    let gpu = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone())?;
    if state.device != Some(gpu.id()) {
        *state = CloudRender {
            device: Some(gpu.id()),
            ..Default::default()
        };
    }
    let noise = world.get_resource::<CloudNoiseState>()?.textures.clone()?;
    let params = GpuClouds::for_scene(world, &clouds, atmosphere, pre_exposure);
    let mut textures = world.remove_resource::<TextureStore>()?;
    let weather = state
        .weather
        .resolve(world, &gpu, &mut textures, clouds.weather_map);
    world.insert_resource(textures);
    let (handle, weather) = weather?;
    Some(CloudField {
        key: CloudKey {
            params,
            weather: handle,
        },
        noise,
        weather,
    })
}

pub(crate) fn capture_field(world: &mut World) -> Option<CloudField> {
    let mut state = world.remove_resource::<CloudRender>()?;
    let atmosphere = crate::atmosphere_luts::capture_atmosphere(world);
    let field = prepare_field(world, &mut state, atmosphere.as_ref(), 1.0);
    world.insert_resource(state);
    field
}

pub(crate) fn build_march(graph: &mut RenderGraph, world: &World, resolution_scale: f32) {
    let Some(state) = world.get_resource::<CloudRender>() else {
        return;
    };
    let (Some(gpu), Some(inputs), Some(camera)) = (
        &state.gpu,
        &state.inputs,
        world.get_resource::<SceneCameraBuffer>(),
    ) else {
        return;
    };
    let gpu = Arc::clone(gpu);
    let inputs = inputs.clone();
    let camera = camera.0;
    graph.add_compute_pass("cloud_march", |builder| {
        builder.read("depth");
        // Forward opaque draws can update an existing depth attachment.
        // Their HDR writer chain orders this depth sample after those draws.
        if builder.has_resource("hdr") {
            builder.read("hdr");
        }
        for name in [TRANSPORT, BACKGROUND] {
            builder.write_color_scaled_matching(
                name,
                acacia_gpu::api::TextureFormat::Rgba16Float,
                "depth",
                resolution_scale,
            );
        }
        builder.write_color_scaled_matching(
            DEPTH,
            acacia_gpu::api::TextureFormat::R32Float,
            "depth",
            resolution_scale,
        );
        builder.set_compute_execute(move |context, resources| {
            if let Err(error) = gpu.march(context.pass(), resources, camera, &inputs) {
                tracing::error!("Cloud march failed: {error}");
            }
        });
    });
}

pub(crate) fn build_composite(graph: &mut RenderGraph, world: &World) {
    if !graph.has_resource(TRANSPORT) {
        return;
    }
    let Some(gpu) = world
        .get_resource::<CloudRender>()
        .and_then(|state| state.gpu.clone())
    else {
        return;
    };
    let Some(camera) = world
        .get_resource::<SceneCameraBuffer>()
        .map(|camera| camera.0)
    else {
        return;
    };
    graph.add_pass("cloud_composite", |builder| {
        for name in [TRANSPORT, BACKGROUND, DEPTH, "depth"] {
            builder.read(name);
        }
        if gpu.target.sample_count > 1 {
            builder.read_depth("depth");
        }
        builder.write_color("hdr", gpu.target.hdr_format);
        builder.set_execute(move |context, resources| {
            if let Err(error) = gpu.composite(context.pass(), resources, camera) {
                tracing::error!("Cloud composite failed: {error}");
            }
        });
    });
}
