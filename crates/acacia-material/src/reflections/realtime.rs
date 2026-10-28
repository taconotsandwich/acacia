use super::*;
use acacia_gpu::{
    Handle as GpuHandle, RenderTexture, RenderTextureFormat, RenderTextureRegistry, TextureStore,
};
use acacia_light3d::{IblFilter, IblPrefilteredEnv, ReflectionProbeRequests, PREFILTER_BASE_SIZE};
use acacia_render::RenderPipelineFrame;
use std::collections::HashMap;

mod cycle;
use cycle::{CaptureKey, Cycle};

struct RuntimeProbe {
    cycle: Cycle,
    raw: Option<api::Texture>,
    completed: Option<Arc<IblPrefilteredEnv>>,
}

#[derive(Default)]
pub(super) struct RuntimeState {
    probes: HashMap<Entity, RuntimeProbe>,
    target: Option<GpuHandle<RenderTexture>>,
    filter: Option<Arc<IblFilter>>,
}

impl RuntimeState {
    pub fn completed(&self, entity: Entity) -> Option<Arc<IblPrefilteredEnv>> {
        self.probes.get(&entity)?.completed.clone()
    }

    pub fn retire_target(&mut self, world: &mut World) {
        if world.get_resource::<RenderTextureRegistry>().is_none()
            || world.get_resource::<TextureStore>().is_none()
        {
            return;
        }
        if let Some(target) = self.target.take() {
            if let (Some(mut registry), Some(mut textures)) = (
                world.remove_resource::<RenderTextureRegistry>(),
                world.remove_resource::<TextureStore>(),
            ) {
                registry.destroy_with_gpu_textures(target, &mut textures);
                world.insert_resource(registry);
                world.insert_resource(textures);
            }
        }
    }
}

struct CaptureJob {
    entity: Entity,
    faces: Vec<crate::systems::ProbeFace>,
}

/// One admitted attempt's candidates and faces. Cycle/request state is back in
/// the world before frame passes; planning itself completes or publishes none.
pub(crate) struct CapturePlan {
    gpu: GpuDevice,
    shaders: Arc<acacia_shader::ShaderLibrary>,
    jobs: Vec<CaptureJob>,
}

impl CapturePlan {
    pub fn views(&self) -> impl Iterator<Item = acacia_render::PlannedRenderView> + '_ {
        self.jobs
            .iter()
            .flat_map(|job| job.faces.iter().map(|face| face.receiver()))
    }
}

pub(crate) fn plan_capture(world: &mut World) -> Option<CapturePlan> {
    drop(world.get_resource::<ReflectionState>()?);
    let gpu = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone())?;
    let shaders = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| cache.library().clone())?;
    let mut state = world.remove_resource::<ReflectionState>().unwrap();
    if state.device != Some(gpu.id()) {
        state.runtime.retire_target(world);
        state = ReflectionState {
            device: Some(gpu.id()),
            ..Default::default()
        };
        world.remove_resource::<ReflectionLighting>();
    }
    let mut candidates = Vec::new();
    world.query_each::<(Entity, &ReflectionProbe, &GlobalTransform3D), Active, ()>(
        |(entity, probe, transform)| {
            if valid(probe, transform)
                && (probe.mode == ReflectionProbeMode::Realtime
                    || state.loaded.iter().any(|loaded| loaded.entity == entity))
            {
                candidates.push((entity, probe.clone(), *transform));
            }
        },
    );
    candidates.sort_by_key(|(entity, probe, _)| (std::cmp::Reverse(probe.importance), *entity));
    candidates.truncate(MAX_REFLECTION_PROBES);
    candidates.retain(|(_, probe, _)| probe.mode == ReflectionProbeMode::Realtime);
    state.runtime.probes.retain(|entity, _| {
        candidates
            .iter()
            .any(|(candidate, _, _)| candidate == entity)
    });
    let requests = world
        .remove_resource::<ReflectionProbeRequests>()
        .unwrap_or_default();
    let mut jobs = Vec::new();
    for (entity, probe, transform) in candidates {
        let entry = state
            .runtime
            .probes
            .entry(entity)
            .or_insert_with(|| RuntimeProbe {
                cycle: Cycle::default(),
                raw: None,
                completed: None,
            });
        let key = CaptureKey {
            position: transform.position,
            culling_mask: probe.culling_mask,
        };
        if entry
            .cycle
            .plan(key, probe.update, requests.contains(entity))
        {
            let budget = if probe.time_sliced { 1 } else { 6 };
            let faces = entry
                .cycle
                .planned_faces(budget)
                .map(|face| {
                    crate::systems::plan_probe_face(
                        entity,
                        transform.position,
                        probe.culling_mask,
                        face,
                    )
                })
                .collect();
            jobs.push(CaptureJob { entity, faces });
        }
    }
    if state.runtime.probes.is_empty() {
        state.runtime.retire_target(world);
    }
    world.insert_resource(state);
    Some(CapturePlan { gpu, shaders, jobs })
}

pub(crate) fn capture(
    world: &mut World,
    frame: &mut RenderPipelineFrame<'_>,
    plan: Option<CapturePlan>,
) {
    let Some(CapturePlan { gpu, shaders, jobs }) = plan else {
        return;
    };
    let Some(mut state) = world.remove_resource::<ReflectionState>() else {
        return;
    };
    if !jobs.is_empty() {
        let result = ensure_gpu(world, &gpu, &shaders, &mut state);
        if let Err(error) = result {
            tracing::warn!("reflection capture setup failed: {error}");
        } else {
            crate::systems::with_probe_capture_state(world, |world| {
                for CaptureJob { entity, faces } in jobs {
                    if let Err(error) =
                        capture_probe(world, frame, &gpu, &mut state, entity, &faces)
                    {
                        tracing::warn!("reflection capture failed: {error}");
                    }
                }
            });
        }
    }
    world.insert_resource(state);
    super::prepare(world);
}

fn ensure_gpu(
    world: &mut World,
    gpu: &GpuDevice,
    shaders: &acacia_shader::ShaderLibrary,
    state: &mut ReflectionState,
) -> Result<(), acacia_shader::ShaderError> {
    if state.copy.is_none() {
        state.copy = Some(Arc::new(copy::ReflectionCopy::new(gpu, shaders)?));
    }
    if state.runtime.filter.is_none() {
        state.runtime.filter = Some(Arc::new(IblFilter::new(gpu, shaders)?));
    }
    let hdr_format = world
        .get_resource::<acacia_render::RenderTargetSettings>()
        .map_or(api::TextureFormat::Rgba16Float, |settings| {
            settings.hdr_format
        });
    let format = RenderTextureFormat::from_color_format(hdr_format).ok_or_else(|| {
        acacia_gpu::GpuError::Command("unsupported reflection capture color format".into())
    })?;
    let target_matches = match (
        world.get_resource::<RenderTextureRegistry>(),
        world.get_resource::<TextureStore>(),
    ) {
        (Some(registry), Some(textures)) => state
            .runtime
            .target
            .and_then(|target| registry.get(target))
            .and_then(|target| target.color_texture)
            .and_then(|texture| textures.texture(texture).ok())
            .is_some_and(|texture| texture.format() == hdr_format),
        _ => return Ok(()),
    };
    if !target_matches {
        state.runtime.retire_target(world);
    }
    if state.runtime.target.is_none() {
        if world.get_resource::<RenderTextureRegistry>().is_none()
            || world.get_resource::<TextureStore>().is_none()
        {
            return Ok(());
        }
        let (Some(mut registry), Some(mut textures)) = (
            world.remove_resource::<RenderTextureRegistry>(),
            world.remove_resource::<TextureStore>(),
        ) else {
            return Ok(());
        };
        state.runtime.target = registry.create_with_gpu(
            PREFILTER_BASE_SIZE,
            PREFILTER_BASE_SIZE,
            format,
            gpu,
            &mut textures,
        );
        world.insert_resource(registry);
        world.insert_resource(textures);
    }
    Ok(())
}

fn capture_probe(
    world: &mut World,
    frame: &mut RenderPipelineFrame<'_>,
    gpu: &GpuDevice,
    state: &mut ReflectionState,
    entity: Entity,
    faces: &[crate::systems::ProbeFace],
) -> Result<(), String> {
    let target = state
        .runtime
        .target
        .ok_or("reflection capture target unavailable")?;
    let copy = Arc::clone(
        state
            .copy
            .as_ref()
            .ok_or("reflection copy pipeline unavailable")?,
    );
    let filter = Arc::clone(
        state
            .runtime
            .filter
            .as_ref()
            .ok_or("reflection filter unavailable")?,
    );
    let entry = state.runtime.probes.get_mut(&entity).unwrap();
    if entry.raw.is_none() {
        entry.raw = Some(
            gpu.create_texture(&api::TextureDescriptor {
                label: Some("reflection_capture_cube"),
                size: api::Extent3d {
                    width: PREFILTER_BASE_SIZE,
                    height: PREFILTER_BASE_SIZE,
                    depth_or_array_layers: 6,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: api::TextureDimension::D2,
                format: api::TextureFormat::Rgba16Float,
                usage: api::TextureUsages::TEXTURE_BINDING | api::TextureUsages::STORAGE_BINDING,
                view_formats: &[],
            })
            .map_err(|error| error.to_string())?,
        );
    }
    let raw = entry.raw.as_ref().unwrap();
    for planned in faces {
        let face = planned.face;
        if entry.cycle.next_face() != Some(face) {
            return Err("planned reflection face no longer matches its pending cycle".into());
        }
        if !crate::systems::render_probe_face(world, frame, planned, target.to_bits()) {
            return Err("probe face graph or scene-color copy failed".into());
        }
        let texture = {
            let registry = world.resource::<RenderTextureRegistry>();
            registry
                .get(target)
                .and_then(|target| target.color_texture)
                .ok_or("reflection face target disappeared")?
        };
        let source = world
            .resource::<TextureStore>()
            .texture(texture)
            .map_err(|error| error.to_string())?
            .create_view(&api::TextureViewDescriptor {
                dimension: Some(api::TextureViewDimension::D2Array),
                array_layer_count: Some(1),
                ..Default::default()
            });
        let destination = raw.create_view(&api::TextureViewDescriptor {
            dimension: Some(api::TextureViewDimension::D2Array),
            base_array_layer: face,
            array_layer_count: Some(1),
            ..Default::default()
        });
        let group = copy
            .group(gpu, &source, &destination, true)
            .map_err(|error| error.to_string())?;
        let copy = Arc::clone(&copy);
        frame.execute_graph(world, |graph, _| {
            graph.add_compute_pass("reflection_capture_face_copy", |builder| {
                builder.set_side_effect();
                builder.set_compute_execute(move |context, _| {
                    let pass = context.pass();
                    pass.set_pipeline(&copy.pipeline);
                    pass.set_bind_group(0, &group, &[]);
                    pass.dispatch_workgroups(
                        PREFILTER_BASE_SIZE.div_ceil(8),
                        PREFILTER_BASE_SIZE.div_ceil(8),
                        1,
                    );
                });
            });
        })?;
        entry.cycle.face_completed();
    }
    if entry.cycle.ready_to_filter() {
        let completed = IblPrefilteredEnv::new_empty(gpu).map_err(|error| error.to_string())?;
        let source = raw.create_view(&api::TextureViewDescriptor {
            dimension: Some(api::TextureViewDimension::Cube),
            ..Default::default()
        });
        let targets = filter
            .targets(gpu, &source, &completed)
            .map_err(|error| error.to_string())?;
        frame.execute_graph(world, |graph, _| {
            graph.add_compute_pass("reflection_capture_prefilter", |builder| {
                builder.set_side_effect();
                builder.set_compute_execute(move |context, _| {
                    filter.dispatch(context.pass(), &targets)
                });
            });
        })?;
        entry.completed = Some(Arc::new(completed));
        entry.cycle.published();
    }
    Ok(())
}
