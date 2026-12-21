mod gpu;
mod projection;
mod volume;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::{Aabb3D, Entity};
use acacia_ecs::{Resource, World};
use acacia_gpu::{
    GpuDevice, GpuDeviceId, GpuError, GpuTextureId, TextureStore,
    api::{BufferInitDescriptor, Texture},
};
use acacia_light3d::{CloudShadowSun, CloudShadowView, GpuCloudShadow};
use acacia_render::{
    CurrentRenderCamera, CurrentRenderZones, EnvironmentEffects, FrameRenderViews, FrameTarget,
    camera::CurrentRenderCameraOutput, engine::RhiRenderGraph,
};
use acacia_rhi::BufferUsages;
use acacia_shader::{ShaderError, ShaderVariantCache};
use glam::Vec3;

use crate::cloud_render::{CloudField, CloudQuery, field_for_query, selected_clouds};
use gpu::{Dispatch, ShadowGpu};
use projection::{Packing, include_receiver_points, receiver_bounds, receiver_metadata};
use volume::Volume;

const CACHE: &str = "cloud_shadow_transmission";

#[derive(Clone)]
struct OpticalKey {
    density: [f32; 9],
    weather: GpuTextureId,
    noise: Arc<[Texture; 2]>,
    sun: Entity,
    direction: Vec3,
}

impl OpticalKey {
    fn new(field: &CloudField, sun: CloudShadowSun) -> Result<Self, GpuError> {
        let params = field.key.params;
        let density = [
            params.layer[0],
            params.layer[1],
            params.layer[2],
            params.layer[3],
            params.optics[0],
            params.optics[2],
            params.offset[0],
            params.offset[1],
            params.offset[2],
        ];
        if !density.iter().all(|value| value.is_finite()) || !sun.direction.is_finite() {
            return Err(GpuError::Command("cloud shadow optical field is not finite".into()));
        }
        Ok(Self {
            density,
            weather: field.key.weather,
            noise: field.noise.clone(),
            sun: sun.entity,
            direction: sun.direction,
        })
    }
}

impl PartialEq for OpticalKey {
    fn eq(&self, other: &Self) -> bool {
        self.density == other.density
            && self.weather == other.weather
            && Arc::ptr_eq(&self.noise, &other.noise)
            && self.sun == other.sun
            && self.direction == other.direction
    }
}

struct PreparedField {
    key: OpticalKey,
    bounds: Aabb3D,
    field: CloudField,
    metadata: GpuCloudShadow,
}

/// One bounded world-space volume, regenerated once per admitted frame for all
/// distinct resolved optical fields. No view owns another cloud marcher/cache.
#[derive(Default)]
pub(crate) struct CloudShadows {
    device: Option<GpuDeviceId>,
    gpu: Option<Arc<ShadowGpu>>,
    volume: Option<Volume>,
    generation: u64,
    producer_scheduled: bool,
    encoded: Arc<AtomicU64>,
    produced_frames: Arc<AtomicU64>,
    field_dispatches: Arc<AtomicU64>,
    fields: Vec<PreparedField>,
    dispatches: Vec<Dispatch>,
}
impl Resource for CloudShadows {}

/// Select identity through the same atmosphere-role selector as cloud lighting.
/// Base coverage is deliberately not an eligibility gate: a view zone can
/// resolve it differently. Every output still chooses its own effective field.
pub(crate) fn prepare_sun(world: &mut World) {
    world.remove_resource::<CloudShadowSun>();
    if !selected_clouds(world).is_some_and(|(_, field)| field.casts_shadows && field.extinction > 0.0) {
        return;
    }
    if let Some((entity, light)) = crate::atmosphere_luts::atmosphere_light_slots(world, 1.0)[0] {
        world.insert_resource(CloudShadowSun {
            entity,
            direction: light.direction(),
        });
    }
}

pub(crate) fn prepare_frame(world: &mut World) -> Result<(), acacia_render3d::EnvironmentPrepareError> {
    world.remove_resource::<CloudShadowView>();
    let views = world
        .get_resource::<FrameRenderViews>()
        .map(|views| views.0.clone())
        .unwrap_or_default();
    let sun = world.get_resource::<CloudShadowSun>().map(|sun| *sun);
    let producer_scheduled = acacia_render::frame_schedules_feature(world, "acacia::sky");
    let Some(mut state) = world.remove_resource::<CloudShadows>() else {
        return if producer_scheduled
            && sun.is_some()
            && views
                .iter()
                .any(|view| view.environment_effects.contains(EnvironmentEffects::CLOUDS))
        {
            Err(acacia_render3d::EnvironmentPrepareError::MissingResource(
                "cloud shadow owner is unavailable",
            ))
        } else {
            Ok(())
        };
    };
    state.generation = state.generation.wrapping_add(1).max(1);
    state.encoded.store(0, Ordering::Release);
    state.producer_scheduled = producer_scheduled;
    state.fields.clear();
    state.dispatches.clear();
    let result: Result<(), ShaderError> = (|| {
        let Some(sun) = sun else { return Ok(()) };
        if !producer_scheduled {
            return Ok(());
        }
        if !views
            .iter()
            .any(|view| view.environment_effects.contains(EnvironmentEffects::CLOUDS))
        {
            return Ok(());
        }
        let gpu = world
            .get_resource::<GpuDevice>()
            .map(|gpu| gpu.clone())
            .ok_or_else(|| GpuError::Command("cloud shadow preparation requires a GPU".into()))?;
        if state.device != Some(gpu.id()) {
            if let Some(volume) = &state.volume
                && let Some(store) = world.get_resource_mut::<TextureStore>()
            {
                volume.retire(store);
            }
            state.device = Some(gpu.id());
            state.gpu = None;
            state.volume = None;
        }
        for view in views {
            if !view.environment_effects.contains(EnvironmentEffects::CLOUDS) {
                continue;
            }
            let Some(field) = field_for_query(world, CloudQuery::View(view.zones.clone()), 1.0)? else {
                continue;
            };
            if !field.casts_shadows {
                continue;
            }
            let key = OpticalKey::new(&field, sun)?;
            let corners = view.corners();
            if let Some(existing) = state.fields.iter_mut().find(|candidate| candidate.key == key) {
                include_receiver_points(&mut existing.bounds, &corners)?;
            } else {
                state.fields.push(PreparedField {
                    key,
                    bounds: receiver_bounds(&corners)?,
                    field,
                    metadata: GpuCloudShadow::default(),
                });
            }
        }
        if state.fields.is_empty() {
            return Ok(());
        }
        let packing = Packing::new(state.fields.len())?;
        let library = world
            .get_resource::<ShaderVariantCache>()
            .map(|cache| cache.library().clone())
            .ok_or_else(|| GpuError::Command("cloud shadow shader library is unavailable".into()))?;
        if state.gpu.is_none() {
            state.gpu = Some(Arc::new(ShadowGpu::new(&gpu, &library)?));
        }
        let mut store = world
            .remove_resource::<TextureStore>()
            .ok_or_else(|| GpuError::Command("cloud shadow texture owner is unavailable".into()))?;
        let volume_result = (|| -> Result<(), GpuError> {
            if state.volume.as_ref().is_none_or(|volume| volume.side != packing.side) {
                let new = Volume::new(&gpu, &mut store, packing.side)?;
                if let Some(old) = state.volume.replace(new) {
                    old.retire(&mut store);
                }
            }
            state.volume.as_mut().unwrap().retain_in(&mut store);
            Ok(())
        })();
        world.insert_resource(store);
        volume_result?;
        let cache = state.gpu.as_ref().unwrap().clone();
        let view = state.volume.as_ref().unwrap().view.clone();
        for (index, field) in state.fields.iter_mut().enumerate() {
            field.metadata = receiver_metadata(field.bounds, packing, index)?;
            state
                .dispatches
                .push(cache.snapshot(&gpu, &field.field, field.metadata, sun.direction, &view)?);
        }
        Ok(())
    })();
    world.insert_resource(state);
    result.map_err(acacia_render3d::EnvironmentPrepareError::from)
}

/// The existing sky feature calls this once through its frame-pass hook. All
/// dispatch inputs were snapshotted immutably before begin, without store guards.
pub(crate) fn build_frame(graph: &mut RhiRenderGraph, world: &World) {
    if world.get_resource::<FrameRenderViews>().is_none() || graph.has_resource(CACHE) {
        return;
    }
    let Some(state) = world.get_resource::<CloudShadows>() else {
        return;
    };
    if state.dispatches.is_empty() {
        return;
    }
    let (Some(gpu), Some(volume)) = (&state.gpu, &state.volume) else {
        return;
    };
    graph.import_texture(CACHE, volume.handle);
    let gpu = gpu.clone();
    let fields = state.dispatches.clone();
    let generation = state.generation;
    let encoded = state.encoded.clone();
    let produced_frames = state.produced_frames.clone();
    let field_dispatches = state.field_dispatches.clone();
    graph.add_compute_pass("cloud_shadow_cache", |builder| {
        builder.write_to(CACHE);
        builder.set_side_effect();
        builder.set_compute_execute(move |context, _| {
            gpu.dispatch(context.pass(), &fields);
            field_dispatches.fetch_add(fields.len() as u64, Ordering::Relaxed);
            produced_frames.fetch_add(1, Ordering::Relaxed);
            encoded.store(generation, Ordering::Release);
        });
    });
}

#[derive(Debug)]
struct CloudShadowViewError(ShaderError);

impl std::fmt::Display for CloudShadowViewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cloud shadow view failed: {}", self.0)
    }
}

impl std::error::Error for CloudShadowViewError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

pub(crate) fn prepare_view(world: &mut World) {
    world.remove_resource::<CloudShadowView>();
    if let Err(error) = view(world)
        && let Some(target) = world.get_resource::<FrameTarget>()
    {
        target.record_render_failure(Box::new(CloudShadowViewError(error)));
    }
}

fn view(world: &mut World) -> Result<(), ShaderError> {
    if world
        .get_resource::<FrameTarget>()
        .is_some_and(|target| target.render_failure().is_some())
    {
        return Ok(());
    }
    if !world
        .get_resource::<CurrentRenderCameraOutput>()
        .is_some_and(|output| output.environment_effects.contains(EnvironmentEffects::CLOUDS))
    {
        return Ok(());
    }
    if world
        .get_resource::<CurrentRenderCamera>()
        .is_some_and(|camera| camera.kind == Some(acacia_render::CameraSourceKind::Camera2D))
    {
        return Ok(());
    }
    let Some(sun) = world.get_resource::<CloudShadowSun>().map(|sun| *sun) else {
        return Ok(());
    };
    let scheduled = world
        .get_resource::<CloudShadows>()
        .ok_or_else(|| GpuError::Command("cloud shadow owner is unavailable".into()))?
        .producer_scheduled;
    if !scheduled {
        return Ok(());
    }
    let camera = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|camera| camera.entity);
    let capture = world
        .get_resource::<CurrentRenderCameraOutput>()
        .is_some_and(|output| output.capture);
    let Some(receivers) = world.get_resource::<FrameRenderViews>().map(|views| {
        views
            .0
            .iter()
            .any(|view| view.camera_entity == camera && view.capture == capture)
    }) else {
        return Err(GpuError::Command("cloud shadow receiver plan is unavailable".into()).into());
    };
    if !receivers {
        return Ok(());
    }
    let query = world.get_resource::<CurrentRenderZones>().map(|zones| zones.clone());
    let Some(field) = field_for_query(world, CloudQuery::View(query), 1.0)? else {
        return Ok(());
    };
    if !field.casts_shadows {
        return Ok(());
    }
    let key = OpticalKey::new(&field, sun)?;
    let (view, metadata) = {
        let state = world
            .get_resource::<CloudShadows>()
            .ok_or_else(|| GpuError::Command("cloud shadow owner is unavailable".into()))?;
        if state.encoded.load(Ordering::Acquire) != state.generation {
            return Err(GpuError::Command("cloud shadow frame producer did not complete encoding".into()).into());
        }
        let field =
            state.fields.iter().find(|field| field.key == key).ok_or_else(|| {
                GpuError::Command("resolved cloud field is absent from the current receiver plan".into())
            })?;
        let volume = state
            .volume
            .as_ref()
            .ok_or_else(|| GpuError::Command("cloud shadow transmission volume is unavailable".into()))?;
        (volume.view.clone(), field.metadata)
    };
    let gpu = world
        .get_resource::<GpuDevice>()
        .map(|gpu| gpu.clone())
        .ok_or_else(|| GpuError::Command("cloud shadow view requires a GPU".into()))?;
    let parameters = gpu.create_buffer_init(&BufferInitDescriptor {
        label: Some("cloud shadow receiver snapshot"),
        contents: bytemuck::bytes_of(&metadata),
        usage: BufferUsages::UNIFORM,
    })?;
    world.insert_resource(CloudShadowView { view, parameters });
    Ok(())
}

#[cfg(test)]
#[path = "tests/cloud_shadows/gpu.rs"]
mod gpu_tests;

#[cfg(test)]
#[path = "tests/cloud_shadows/noop.rs"]
mod noop_tests;
