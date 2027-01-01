use super::bake::{self, PendingBake, Readback, ReflectionBakeError, ReflectionBakeEvent};
use super::*;
use acacia_core::engine::ToGlam;
use acacia_gpu::{RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry, TextureStore};
use acacia_light3d::{IblFilter, IblPrefilteredEnv, PREFILTER_BASE_SIZE};
use acacia_render::RenderFrame;
use acacia_rhi::Handle as GpuHandle;
use std::collections::HashMap;
use std::task::Poll;

mod cycle;
use cycle::{CaptureKey, Cycle};

struct RuntimeProbe {
    cycle: Cycle,
    raw: Option<api::Texture>,
    completed: Option<Arc<IblPrefilteredEnv>>,
}

struct ActiveBake {
    request: PendingBake,
    started: bool,
    readback: Option<Readback>,
}

#[derive(Default)]
pub(super) struct RuntimeState {
    probes: HashMap<Entity, RuntimeProbe>,
    bakes: HashMap<Entity, ActiveBake>,
    target: Option<GpuHandle<RuntimeRenderTextureEntry>>,
    filter: Option<Arc<IblFilter>>,
}

impl RuntimeState {
    pub fn completed(&self, entity: Entity) -> Option<Arc<IblPrefilteredEnv>> {
        self.probes.get(&entity)?.completed.clone()
    }

    fn fail_bakes(&mut self, error: &str) {
        for (_, bake) in self.bakes.drain() {
            bake.request.finish(Err(ReflectionBakeError::Bake(error.to_string())));
        }
    }

    fn receive_bakes(&mut self, world: &mut World) {
        for request in bake::take_requests(world) {
            if let std::collections::hash_map::Entry::Vacant(slot) = self.bakes.entry(request.entity) {
                slot.insert(ActiveBake {
                    request,
                    started: false,
                    readback: None,
                });
            } else {
                request.finish(Err(ReflectionBakeError::Bake(
                    "A bake of this probe is already active.".into(),
                )));
            }
        }
        let finished: Vec<_> = self
            .bakes
            .iter_mut()
            .filter_map(|(&entity, bake)| {
                if bake.request.cancelled() {
                    return Some((entity, Err(ReflectionBakeError::Cancelled)));
                }
                match bake.readback.as_mut().map(Readback::poll) {
                    Some(Poll::Ready(result)) => Some((
                        entity,
                        result.map_err(|error| ReflectionBakeError::Bake(error.to_string())),
                    )),
                    _ => None,
                }
            })
            .collect();
        for (entity, result) in finished {
            self.bakes.remove(&entity).unwrap().request.finish(result);
        }
    }

    pub fn retire_target(&mut self, world: &mut World) {
        if world.get_resource::<RuntimeRenderTextureRegistry>().is_none()
            || world.get_resource::<TextureStore>().is_none()
        {
            return;
        }
        if let Some(target) = self.target.take()
            && let (Some(mut registry), Some(mut textures)) = (
                world.remove_resource::<RuntimeRenderTextureRegistry>(),
                world.remove_resource::<TextureStore>(),
            )
        {
            registry.destroy_with_gpu_textures(target, &mut textures);
            world.insert_resource(registry);
            world.insert_resource(textures);
        }
    }
}

struct CaptureJob {
    entity: Entity,
    faces: Vec<crate::systems::ProbeFace>,
}

/// One admitted attempt's candidates and faces. Cycle/request state is back in
/// the world before frame passes; planning itself completes or publishes none.
struct CapturePlan {
    gpu: GpuDevice,
    shaders: Arc<acacia_shader::ShaderLibrary>,
    jobs: Vec<CaptureJob>,
}

impl CapturePlan {
    fn views(&self) -> impl Iterator<Item = acacia_render::PlannedRenderView> + '_ {
        self.jobs
            .iter()
            .flat_map(|job| job.faces.iter().map(|face| face.receiver()))
    }
}

/// The captures planned for the frame being rendered.
struct PlannedCapture(CapturePlan);

impl Resource for PlannedCapture {}

/// Plan the frame's captures, and add their faces to the frame's receiver
/// views.
pub(crate) fn plan_frame_capture(world: &mut World) {
    let Some(plan) = plan_capture(world) else {
        world.remove_resource::<PlannedCapture>();
        return;
    };
    if world.get_resource::<acacia_render::FrameRenderViews>().is_none() {
        world.insert_resource(acacia_render::FrameRenderViews(Vec::new()));
    }
    world
        .resource_mut::<acacia_render::FrameRenderViews>()
        .0
        .extend(plan.views());
    world.insert_resource(PlannedCapture(plan));
}

/// Render the captures planned for the frame.
pub(crate) fn render_frame_capture(world: &mut World, frame: &mut RenderFrame<'_>) {
    let plan = world.remove_resource::<PlannedCapture>().map(|planned| planned.0);
    capture(world, frame, plan);
}

fn plan_capture(world: &mut World) -> Option<CapturePlan> {
    bake::retire_readbacks();
    if world.get_resource::<ReflectionState>().is_none() {
        bake::fail_queued(world, "Reflection rendering is unavailable.");
        return None;
    }
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        bake::fail_queued(world, "Reflection GPU is unavailable.");
        return None;
    };
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| cache.library().clone())
    else {
        bake::fail_queued(world, "Reflection shaders are unavailable.");
        return None;
    };
    let mut state = world.remove_resource::<ReflectionState>().unwrap();
    if state.device != Some(gpu.id()) {
        state
            .runtime
            .fail_bakes("The GPU device changed during reflection baking.");
        state.runtime.retire_target(world);
        state = ReflectionState {
            device: Some(gpu.id()),
            ..Default::default()
        };
        world.remove_resource::<ReflectionLighting>();
    }
    state.runtime.receive_bakes(world);
    let mut authored = Vec::new();
    let mut candidates = Vec::new();
    world.query_each::<(Entity, &ReflectionProbe, &WorldTransform3D), Active, ()>(|(entity, probe, transform)| {
        if valid(probe, transform) {
            authored.push((entity, probe.clone(), *transform));
        }
        if valid(probe, transform)
            && (probe.mode() == ReflectionProbeMode::Realtime
                || state.loaded.iter().any(|loaded| loaded.entity == entity))
        {
            candidates.push((entity, probe.clone(), *transform));
        }
    });
    authored.sort_by_key(|(entity, _, _)| *entity);
    candidates.sort_by_key(|(entity, probe, _)| (std::cmp::Reverse(probe.importance()), *entity));
    candidates.truncate(MAX_REFLECTION_PROBES);
    candidates.retain(|(_, probe, _)| probe.mode() == ReflectionProbeMode::Realtime);
    let invalid: Vec<_> = state
        .runtime
        .bakes
        .keys()
        .copied()
        .filter(|entity| !authored.iter().any(|(candidate, _, _)| candidate == entity))
        .collect();
    for entity in invalid {
        state
            .runtime
            .bakes
            .remove(&entity)
            .unwrap()
            .request
            .finish(Err(ReflectionBakeError::Bake(
                "The requested probe is missing, disabled or invalid.".into(),
            )));
    }
    state.runtime.probes.retain(|entity, _| {
        state.runtime.bakes.contains_key(entity) || candidates.iter().any(|(candidate, _, _)| candidate == entity)
    });
    let requests = acacia_light3d::engine::take_reflection_probe_requests(world);
    let mut jobs = Vec::new();
    for (entity, probe, transform) in candidates {
        let entry = state.runtime.probes.entry(entity).or_insert_with(|| RuntimeProbe {
            cycle: Cycle::default(),
            raw: None,
            completed: None,
        });
        let key = CaptureKey {
            position: transform.position().to_glam(),
            culling_mask: probe.culling_mask().value(),
        };
        if entry.cycle.plan(key, probe.update(), requests.contains(entity)) {
            let budget = if probe.time_sliced() { 1 } else { 6 };
            let faces = entry
                .cycle
                .planned_faces(budget)
                .map(|face| {
                    crate::systems::plan_probe_face(
                        world,
                        entity,
                        transform.position().to_glam(),
                        probe.culling_mask().value(),
                        face,
                    )
                })
                .collect();
            jobs.push(CaptureJob { entity, faces });
        }
    }
    jobs.retain(|job| !state.runtime.bakes.contains_key(&job.entity));
    let mut bake_budget = 1;
    for (entity, probe, transform) in authored {
        let Some(bake) = state.runtime.bakes.get_mut(&entity) else {
            continue;
        };
        if bake.readback.is_some() || bake_budget == 0 {
            continue;
        }
        bake_budget -= 1;
        let entry = state.runtime.probes.entry(entity).or_insert_with(|| RuntimeProbe {
            cycle: Cycle::default(),
            raw: None,
            completed: None,
        });
        let key = CaptureKey {
            position: transform.position().to_glam(),
            culling_mask: probe.culling_mask().value(),
        };
        if !bake.started {
            entry.cycle.restart(key);
            bake.started = true;
        } else {
            entry
                .cycle
                .plan(key, acacia_light3d::ReflectionProbeUpdate::OnDemand, false);
        }
        let faces = entry
            .cycle
            .planned_faces(1)
            .map(|face| {
                crate::systems::plan_probe_face(
                    world,
                    entity,
                    transform.position().to_glam(),
                    probe.culling_mask().value(),
                    face,
                )
            })
            .collect();
        jobs.push(CaptureJob { entity, faces });
    }
    if state.runtime.probes.is_empty() {
        state.runtime.retire_target(world);
    }
    world.insert_resource(state);
    Some(CapturePlan { gpu, shaders, jobs })
}

fn capture(world: &mut World, frame: &mut RenderFrame<'_>, plan: Option<CapturePlan>) {
    let Some(CapturePlan { gpu, shaders, jobs }) = plan else {
        return;
    };
    let Some(mut state) = world.remove_resource::<ReflectionState>() else {
        return;
    };
    if !jobs.is_empty() {
        let result = ensure_gpu(world, &gpu, &shaders, &mut state);
        if let Err(error) = result {
            state
                .runtime
                .fail_bakes(&format!("Reflection capture setup failed: {error}"));
            tracing::warn!("reflection capture setup failed: {error}");
        } else {
            crate::systems::with_probe_capture_state(world, |world| {
                for CaptureJob { entity, faces } in jobs {
                    if let Err(error) = capture_probe(world, frame, &gpu, &mut state, entity, &faces) {
                        if let Some(bake) = state.runtime.bakes.remove(&entity) {
                            bake.request.finish(Err(ReflectionBakeError::Bake(error.clone())));
                        }
                        tracing::warn!("reflection capture failed: {error}");
                    } else if let Some(bake) = state.runtime.bakes.get_mut(&entity) {
                        let entry = state.runtime.probes.get(&entity).unwrap();
                        let _ = bake
                            .request
                            .events
                            .send(ReflectionBakeEvent::FacesCompleted(entry.cycle.completed_faces()));
                        if entry.cycle.completed_faces() == 6 {
                            match entry
                                .completed
                                .as_ref()
                                .ok_or_else(|| "Filtered probe unavailable".to_string())
                                .and_then(|image| Readback::start(&gpu, image).map_err(|error| error.to_string()))
                            {
                                Ok(readback) => bake.readback = Some(readback),
                                Err(error) => {
                                    state
                                        .runtime
                                        .bakes
                                        .remove(&entity)
                                        .unwrap()
                                        .request
                                        .finish(Err(ReflectionBakeError::Bake(error)));
                                }
                            }
                        }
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
        .map_or(acacia_rhi::TextureFormat::Rgba16Float, |settings| settings.hdr_format);
    let format = acacia_gpu::engine::texture_format_from_rhi(hdr_format)
        .filter(|format| format.supports_render_texture())
        .ok_or_else(|| acacia_gpu::GpuError::Command("unsupported reflection capture color format".into()))?;
    let target_matches = match (
        world.get_resource::<RuntimeRenderTextureRegistry>(),
        world.get_resource::<TextureStore>(),
    ) {
        (Some(registry), Some(textures)) => state
            .runtime
            .target
            .and_then(|target| registry.get(target))
            .and_then(|target| acacia_gpu::engine::RuntimeRenderTextureState::of(target).color_texture)
            .and_then(|texture| textures.texture(texture).ok())
            .is_some_and(|texture| texture.format() == hdr_format),
        _ => return Ok(()),
    };
    if !target_matches {
        state.runtime.retire_target(world);
    }
    if state.runtime.target.is_none() {
        if world.get_resource::<RuntimeRenderTextureRegistry>().is_none()
            || world.get_resource::<TextureStore>().is_none()
        {
            return Ok(());
        }
        let (Some(mut registry), Some(mut textures)) = (
            world.remove_resource::<RuntimeRenderTextureRegistry>(),
            world.remove_resource::<TextureStore>(),
        ) else {
            return Ok(());
        };
        state.runtime.target = registry
            .create_with_gpu(PREFILTER_BASE_SIZE, PREFILTER_BASE_SIZE, format, gpu, &mut textures)
            .ok();
        world.insert_resource(registry);
        world.insert_resource(textures);
    }
    Ok(())
}

fn capture_probe(
    world: &mut World,
    frame: &mut RenderFrame<'_>,
    gpu: &GpuDevice,
    state: &mut ReflectionState,
    entity: Entity,
    faces: &[crate::systems::ProbeFace],
) -> Result<(), String> {
    let target = state.runtime.target.ok_or("reflection capture target unavailable")?;
    let copy = Arc::clone(state.copy.as_ref().ok_or("reflection copy pipeline unavailable")?);
    let filter = Arc::clone(state.runtime.filter.as_ref().ok_or("reflection filter unavailable")?);
    let entry = state.runtime.probes.get_mut(&entity).unwrap();
    if entry.raw.is_none() {
        entry.raw = Some(
            gpu.create_texture(
                &acacia_rhi::TextureDescriptor::new(
                    acacia_rhi::Extent3d {
                        width: PREFILTER_BASE_SIZE,
                        height: PREFILTER_BASE_SIZE,
                        depth_or_array_layers: 6,
                    },
                    acacia_rhi::TextureDimension::D2,
                    acacia_rhi::TextureFormat::Rgba16Float,
                    acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::STORAGE_BINDING,
                )
                .with_label("reflection_capture_cube"),
            )
            .map_err(|error| error.to_string())?,
        );
    }
    let raw = entry.raw.as_ref().unwrap();
    for planned in faces {
        let face = planned.face;
        if entry.cycle.next_face() != Some(face) {
            return Err("planned reflection face no longer matches its pending cycle".into());
        }
        if !crate::systems::render_probe_face(world, frame, planned, target.value()) {
            return Err("probe face graph or scene-color copy failed".into());
        }
        let texture = {
            let registry = world.resource::<RuntimeRenderTextureRegistry>();
            registry
                .get(target)
                .and_then(|target| acacia_gpu::engine::RuntimeRenderTextureState::of(target).color_texture)
                .ok_or("reflection face target disappeared")?
        };
        let source = world
            .resource::<TextureStore>()
            .texture(texture)
            .map_err(|error| error.to_string())?
            .create_view(&acacia_rhi::TextureViewDescriptor {
                dimension: Some(acacia_rhi::TextureViewDimension::D2Array),
                array_layer_count: Some(1),
                ..Default::default()
            });
        let destination = raw.create_view(&acacia_rhi::TextureViewDescriptor {
            dimension: Some(acacia_rhi::TextureViewDimension::D2Array),
            base_array_layer: face,
            array_layer_count: Some(1),
            ..Default::default()
        });
        let group = copy
            .group(
                gpu,
                &source,
                &destination,
                true,
                acacia_rhi::BindGroupLifetime::Transient,
            )
            .map_err(|error| error.to_string())?;
        let copy = Arc::clone(&copy);
        frame
            .execute_graph(world, |graph, _| {
                graph.add_compute_pass("reflection_capture_face_copy", |builder| {
                    builder.set_side_effect();
                    builder.set_compute_execute(move |context, _| {
                        let pass = context.pass();
                        pass.set_pipeline(&copy.pipeline);
                        pass.set_bind_group(0, &group, &[]);
                        pass.dispatch_workgroups(PREFILTER_BASE_SIZE.div_ceil(8), PREFILTER_BASE_SIZE.div_ceil(8), 1);
                    });
                });
            })
            .map_err(|error| error.to_string())?;
        entry.cycle.face_completed();
    }
    if entry.cycle.ready_to_filter() {
        let completed = IblPrefilteredEnv::new_empty(gpu).map_err(|error| error.to_string())?;
        let source = raw.create_view(&acacia_rhi::TextureViewDescriptor {
            dimension: Some(acacia_rhi::TextureViewDimension::Cube),
            ..Default::default()
        });
        let targets = filter
            .targets(gpu, &source, &completed)
            .map_err(|error| error.to_string())?;
        frame
            .execute_graph(world, |graph, _| {
                graph.add_compute_pass("reflection_capture_prefilter", |builder| {
                    builder.set_side_effect();
                    builder.set_compute_execute(move |context, _| filter.dispatch(context.pass(), &targets));
                });
            })
            .map_err(|error| error.to_string())?;
        entry.completed = Some(Arc::new(completed));
        entry.cycle.published();
    }
    Ok(())
}
