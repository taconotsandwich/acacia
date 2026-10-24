mod gpu;
mod params;
mod weather;

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform3D, Resource, World};
use acacia_gpu::{api::BindGroup, GpuDevice, GpuDeviceId, TextureStore};
use acacia_material::PipelineTarget;
use acacia_render::{
    camera::CurrentRenderCameraOutput, CurrentRenderCamera, EnvironmentEffects, RenderGraph,
    RenderTargetSettings,
};
use acacia_render3d::SceneCameraBuffer;
use acacia_shader::{ShaderError, ShaderVariantCache};

use crate::cloud_noise_upload::CloudNoiseState;
use crate::VolumetricClouds;
use gpu::CloudGpu;
use params::GpuClouds;
use weather::CloudWeather;

const TRANSPORT: &str = "cloud_transport";

#[derive(Default)]
pub(crate) struct CloudRender {
    device: Option<GpuDeviceId>,
    gpu: Option<Arc<CloudGpu>>,
    inputs: Option<BindGroup>,
    weather: CloudWeather,
}

impl Resource for CloudRender {}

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
    if !world
        .get_resource::<CurrentRenderCameraOutput>()
        .is_some_and(|view| {
            view.environment_effects
                .contains(EnvironmentEffects::CLOUDS)
        })
    {
        return Ok(None);
    }
    let camera = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|camera| camera.entity);
    if camera
        .and_then(|entity| world.get_component::<GlobalTransform3D>(entity))
        .is_none()
    {
        return Ok(None);
    }
    let mut selected: Option<(Entity, VolumetricClouds)> = None;
    world.query_each::<(Entity, &VolumetricClouds), Active, ()>(|(entity, clouds)| {
        if clouds.validate().is_ok() && selected.as_ref().is_none_or(|(lowest, _)| entity < *lowest)
        {
            selected = Some((entity, clouds.clone()));
        }
    });
    let Some((_, clouds)) =
        selected.filter(|(_, clouds)| clouds.coverage > 0.0 && clouds.extinction > 0.0)
    else {
        return Ok(None);
    };
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return Ok(None);
    };
    if state.device != Some(gpu.id()) {
        *state = CloudRender {
            device: Some(gpu.id()),
            ..Default::default()
        };
    }
    let Some(noise) = world
        .get_resource::<CloudNoiseState>()
        .and_then(|state| state.textures.clone())
    else {
        return Ok(None);
    };
    let Some(library) = world
        .get_resource::<ShaderVariantCache>()
        .map(|shaders| shaders.library().clone())
    else {
        return Ok(None);
    };
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let sky = world
        .get_resource::<acacia_light3d::EnvironmentLighting>()
        .map(|environment| environment.sh.clone());
    let atmosphere = crate::atmosphere_luts::view_atmosphere(world);
    let params = GpuClouds::for_view(world, &clouds, atmosphere.as_ref());
    let Some(mut textures) = world.remove_resource::<TextureStore>() else {
        return Ok(None);
    };
    let weather = state
        .weather
        .resolve(world, &gpu, &mut textures, clouds.weather_map);
    world.insert_resource(textures);
    let Some(weather) = weather else {
        return Ok(None);
    };
    if state
        .gpu
        .as_ref()
        .is_none_or(|gpu| gpu.target != PipelineTarget::of(&settings))
    {
        state.gpu = Some(Arc::new(CloudGpu::new(&gpu, &library, &settings)?));
    }
    Ok(Some(state.gpu.as_ref().unwrap().prepare(
        &gpu,
        &params,
        &noise,
        &weather,
        sky.as_ref(),
    )?))
}

pub(crate) fn build_march(graph: &mut RenderGraph, world: &World) {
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
        builder.write_color(TRANSPORT, acacia_gpu::api::TextureFormat::Rgba16Float);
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
    graph.add_pass("cloud_composite", |builder| {
        builder.read(TRANSPORT);
        builder.read_depth("depth");
        builder.write_color("hdr", gpu.target.hdr_format);
        builder.set_execute(move |context, resources| {
            if let Err(error) = gpu.composite(context.pass(), resources) {
                tracing::error!("Cloud composite failed: {error}");
            }
        });
    });
}
