// ---------------------------------------------------------------------------
// Asset resolution
// ---------------------------------------------------------------------------

/// Resolve a [`ParticleEffect`] by id through the [`AssetServer`].
///
/// Returns the loaded asset, or `None` when the id is nil / unknown / still
/// loading. Mirrors the resolve helpers in `acacia-animation3d`: prefer an
/// existing handle, otherwise kick off a load (so a freshly-referenced effect
/// starts loading and resolves on a later frame).
fn resolve_effect(server: &AssetServer, id: AssetId) -> Option<Arc<ParticleEffect>> {
    if id == AssetId::NIL {
        return None;
    }
    if let Some(handle) = server.get_handle::<ParticleEffect>(id) {
        return handle.get();
    }
    if server.has_catalog_entry(id) {
        let handle = server.load::<ParticleEffect>(id);
        if handle.state() == HandleState::Loaded {
            return handle.get();
        }
    }
    None
}

/// Resolve an emitter's authored child effects and run its sub-emitter step.
/// Resolution is skipped entirely for the common effect that authors no
/// sub-emitters.
///
/// Must run before the death/collision event drains below: the release reads
/// those buffers.
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
fn release_sub_emitters<C: ParticleSystemComponent>(
    server: &AssetServer,
    cache: &mut CompiledEffectCache,
    emitter: &mut C,
    effect: &CompiledEffect,
    dt: f32,
    target: ValidationTarget,
    budget: Option<&mut VfxBudget>,
) {
    if effect.sub_emitters.is_empty() && emitter.sub_emitter_states().is_empty() {
        return;
    }
    let children: Vec<Option<Arc<CompiledEffect>>> = effect
        .sub_emitters
        .iter()
        .map(|desc| {
            let id = desc.effect.id();
            resolve_effect(server, id).map(|child| {
                let compiled = cache.get(id, &child);
                cache.report_capabilities(id, &child, target);
                compiled
            })
        })
        .collect();
    emitter.simulate_sub_emitters(effect, &children, dt, budget);
}

// ---------------------------------------------------------------------------
// ECS systems
// ---------------------------------------------------------------------------

/// `Update`-phase system: reset the global particle budget for the new frame
/// and account every emitter's existing live particles against it.
///
/// Runs before the 3D/2D simulate systems (ordered in [`VfxPlugin`]). Resetting
/// to the full [`VfxBudget::global_particle_budget`] and then subtracting *all*
/// emitters' current live counts up front is what makes the global cap correct:
/// by the time any emitter spawns, `frame_remaining` already reflects every
/// existing particle, so a later emitter's large population can never be
/// "spent" by an earlier emitter's spawns. Existing particles are never killed;
/// only the leftover headroom is available for new spawns. No-op when no budget
/// resource is registered.
///
/// Retained populations count even while disabled, inactive or unplaced.
/// GPU admissions are charged independently of delayed readback statistics.
///
/// [`VfxPlugin`]: crate::plugin::VfxPlugin
pub fn vfx_budget_begin_frame(
    budget: Option<ResMut<'_, VfxBudget>>,
    #[cfg(feature = "particles3d")] cpu_3d: Query<
        '_,
        &'static CpuParticleSystem3D,
        IncludeInactive,
    >,
    #[cfg(feature = "particles3d")] gpu_3d: Query<
        '_,
        &'static GpuParticleSystem3D,
        IncludeInactive,
    >,
    #[cfg(feature = "particles2d")] cpu_2d: Query<
        '_,
        &'static CpuParticleSystem2D,
        IncludeInactive,
    >,
    #[cfg(feature = "particles2d")] gpu_2d: Query<
        '_,
        &'static GpuParticleSystem2D,
        IncludeInactive,
    >,
) {
    let Some(mut budget) = budget else {
        return;
    };
    budget.begin_frame();
    #[cfg(feature = "particles3d")]
    {
        for (_, emitter) in cpu_3d.iter() {
            budget.account(emitter.core().budget_count());
        }
        for (_, emitter) in gpu_3d.iter() {
            budget.account(emitter.core().budget_count());
        }
    }
    #[cfg(feature = "particles2d")]
    {
        for (_, emitter) in cpu_2d.iter() {
            budget.account(emitter.core().budget_count());
        }
        for (_, emitter) in gpu_2d.iter() {
            budget.account(emitter.core().budget_count());
        }
    }
}

// ---------------------------------------------------------------------------
// LOD distance and frustum culling
//
// Both simulate systems query the active camera themselves and test each
// emitter's own bounding sphere against its frustum, rather than reading the
// render crates' `VisibilityBitset3D`/`VisibilityBitset2D`: those are written
// per *renderable* entity (`frustum_cull_system` only visits entities with a
// `MeshFilter3D`), so an emitter's bit is never set and testing it would report
// every emitter off-screen. The camera-selection rule here is deliberately the
// same one `frustum_cull_system` uses, so an emitter is culled against the very
// camera the mesh renderers are culled against. See `simulate/culling.rs`.
// ---------------------------------------------------------------------------

#[cfg(any(feature = "particles3d", feature = "particles2d"))]
type ParticleOutputs<'w> = (
    EventWriter<'w, ParticleDeathEvent>,
    EventWriter<'w, ParticleCollisionEvent>,
    EventWriter<'w, ParticleSystemFinishedEvent>,
    Commands<'w>,
);

/// Report a finished emitter and carry out its [`FinishedAction`].
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
fn report_finished(
    commands: &mut Commands<'_>,
    writer: &mut EventWriter<'_, ParticleSystemFinishedEvent>,
    entity: Entity,
    dimension: ParticleDimension,
    action: FinishedAction,
) {
    writer.send(ParticleSystemFinishedEvent::new(entity, dimension));
    match action {
        FinishedAction::None => {}
        FinishedAction::Disable => commands.set_active(entity, false),
        FinishedAction::Destroy => commands.despawn_recursive(entity),
    }
}

/// Forward an emitter's events from its last step and report it if it
/// finished.
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
fn publish_emitter_events<C: ParticleSystemComponent>(
    emitter: &mut C,
    entity: Entity,
    dimension: ParticleDimension,
    compiled: &CompiledEffect,
    outputs: &mut ParticleOutputs<'_>,
) {
    let (death_writer, collision_writer, finished_writer, commands) = outputs;
    if compiled.events.death {
        for event in emitter.drain_death_events() {
            death_writer.send(event);
        }
    }
    if compiled.events.collision {
        for event in emitter.drain_collision_events() {
            collision_writer.send(event);
        }
    }
    if emitter.take_finished() {
        report_finished(
            commands,
            finished_writer,
            entity,
            dimension,
            emitter.finished_action(),
        );
    }
}

/// The emitter's bounding radius for culling: a GPU system's particles stay
/// on the device, so its bound comes from the effect alone.
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
fn culling_radius<C: ParticleSystemComponent>(
    emitter: &C,
    compiled: &CompiledEffect,
    position: C::Vec,
) -> f32 {
    if C::BACKEND == ParticleBackend::Gpu {
        gpu_effect_bound_radius(compiled)
    } else {
        emitter_bounding_radius(emitter.core(), position)
    }
}

/// The 3D cameras the simulate system derives LOD distance and frustum
/// visibility from, and the one camera that excludes the rest when present.
/// Grouped into one system parameter to keep the signature readable.
#[cfg(feature = "particles3d")]
type Camera3dInputs<'w> = (
    Query<'w, (Entity, &'static Camera3D, &'static GlobalTransform3D), Active>,
    Option<Res<'w, acacia_render3d::ExclusiveCamera3D>>,
);

/// The 2D camera state the simulate system derives LOD distance and viewport
/// visibility from. Grouped into one system parameter to keep the signature
/// readable.
#[cfg(feature = "particles2d")]
type Emitters2d<'w, C> = Query<
    'w,
    (Entity, &'static mut C, Option<&'static GlobalTransform2D>, Option<&'static acacia_ecs::RenderLayers>),
    IncludeInactive,
>;

#[cfg(feature = "particles2d")]
type Camera2dInputs<'w> = (
    Query<'w, (Entity, &'static Camera2D, &'static GlobalTransform2D), Active>,
    Option<Res<'w, acacia_render2d::ExclusiveCamera2D>>,
    Option<Res<'w, ScreenSize>>,
    Option<Res<'w, PixelsPerUnit>>,
    Option<Res<'w, acacia_gpu::RenderTextureRegistry>>,
);

/// The frame clock and asset resolver both simulate systems need before they
/// can step anything. Grouped into one system parameter to keep the signatures
/// within the argument limit.
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
type SimulateFrameInputs<'w> = (Option<Res<'w, Time>>, Option<Res<'w, AssetServer>>);

/// `Update`-phase system: simulate every 3D particle system of type `C` (a
/// GPU one records its frame plan).
///
/// Reads `Res<Time>` for the frame delta and `Res<AssetServer>` to resolve each
/// emitter's [`ParticleEffect`]; reads `&GlobalTransform3D` for the emitter world
/// position (and rotation, applied to spawned particles). Threads the shared
/// [`VfxBudget`] through each emitter so spawns are globally clamped, and
/// forwards captured [`ParticleDeathEvent`]s to the `EventWriter`. Emitters with
/// an unloaded effect are skipped. An emitter that does not simulate this frame
/// (inactive in the hierarchy, disabled, or on a node without a transform)
/// still takes on its effect's parameters and simulation space.
///
/// For a [`MeshSurface`](crate::shape::EmitterShape3D::MeshSurface) emitter it
/// resolves the referenced mesh through the [`AssetServer`] and builds (once per
/// unique mesh, cached in [`MeshSampleDataCache`]) the surface-sampling data, then
/// feeds it into the spawn so the emitter spawns ON the mesh surface — the CPU
/// analogue of the GPU prepare path's `resolve_mesh_sample_data` + per-mesh
/// triangle-buffer cache. While the mesh is still loading the data is `None` and
/// the emitter takes the Point fallback, matching the GPU's no-triangles path.
///
/// Reads the active [`Camera3D`] for each emitter's LOD distance and frustum
/// visibility; with no camera in the world every emitter simulates at full LOD
/// and is never culled.
#[cfg(feature = "particles3d")]
pub(crate) fn particle_simulate_3d<C: ParticleSystemComponent<Vec = Vec3>>(
    mut emitters: Query<
        '_,
        (Entity, &'static mut C, Option<&'static GlobalTransform3D>),
        IncludeInactive,
    >,
    (cameras, exclusive): Camera3dInputs<'_>,
    (time, server): SimulateFrameInputs<'_>,
    #[cfg(feature = "physics-3d")] physics: Option<Res<'_, PhysicsWorld3D>>,
    mut budget: Option<ResMut<'_, VfxBudget>>,
    (mut mesh_cache, mut effect_cache): (
        ResMut<'_, crate::shape::MeshSampleDataCache>,
        ResMut<'_, CompiledEffectCache>,
    ),
    mut outputs: ParticleOutputs<'_>,
) {
    let dt = time.map_or(0.0, |time| time.delta_secs());
    let Some(server) = server else {
        for (_, (_, emitter, _)) in emitters.iter_mut() {
            emitter.invalidate_effect();
        }
        return;
    };
    #[cfg(feature = "physics-3d")]
    let collision_provider = physics
        .as_ref()
        .map(|world| PhysicsCollisionProvider3D { world });
    #[cfg(feature = "physics-3d")]
    let collision_provider = collision_provider
        .as_ref()
        .map(|provider| provider as &dyn CollisionProvider);
    // Without the physics-3d gate there is no 3D collision backend; particles
    // simulate with collision disabled.
    #[cfg(not(feature = "physics-3d"))]
    let collision_provider: Option<&dyn CollisionProvider> = None;
    effect_cache.prune();
    let camera = CameraView3D::resolve(
        cameras
            .iter()
            .filter(|(entity, _, _)| {
                acacia_render3d::ExclusiveCamera3D::admits(exclusive.as_deref(), *entity)
            })
            .map(|(_, camera, transform)| (camera, transform)),
    );
    for (activity, (entity, emitter, transform)) in emitters.iter_mut() {
        let id = emitter.effect_ref().id();
        let Some(effect) = resolve_effect(&server, id) else {
            emitter.invalidate_effect();
            continue;
        };
        let compiled = effect_cache.get(id, &effect);
        let transform = match transform {
            Some(transform) if activity.is_active() => transform,
            transform => {
                // Not simulated this frame; its effect's settings still apply.
                let transform = transform.map(|t| EmitterTransform::new(t.position, t.rotation));
                emitter.sync_unsimulated(&compiled, transform);
                continue;
            }
        };
        let target = ValidationTarget::new(C::BACKEND, ParticleDimension::D3);
        effect_cache.report_capabilities(id, &effect, target);
        // The mesh-surface sampling data, built once per mesh and `None` while
        // the mesh loads (the shape then spawns at the emitter origin).
        let mesh_data = compiled
            .shape
            .mesh
            .and_then(|mesh| mesh_cache.get_or_build(&server, mesh));
        let radius = culling_radius(&*emitter, &compiled, transform.position);
        let (distance, visible) =
            emitter_lod_inputs_3d(camera.as_ref(), transform.position, radius);
        let inputs = StepInputs {
            owner: entity,
            transform: EmitterTransform::new(transform.position, transform.rotation),
            seed: emitter.authored_seed(),
            capacity: emitter.capacity_for(compiled.lifecycle.max_particles),
            distance,
            visible,
            budget: budget.as_deref_mut(),
            mesh: mesh_data,
            collision: collision_provider,
        };
        emitter.simulate_compiled(&compiled, dt, inputs);
        release_sub_emitters(
            &server,
            &mut effect_cache,
            &mut *emitter,
            &compiled,
            dt,
            target,
            budget.as_deref_mut(),
        );
        publish_emitter_events(
            &mut *emitter,
            entity,
            ParticleDimension::D3,
            &compiled,
            &mut outputs,
        );
    }
}

/// `Update`-phase system: simulate every 2D particle system of type `C` (a
/// GPU one records its frame plan).
///
/// The 2D analogue of [`particle_simulate_3d`], reading `&GlobalTransform2D`
/// for the emitter world position and (scalar) rotation. Spawned particle
/// directions are rotated by that angle in the XY plane.
///
/// LOD follows the nearest admitted camera on the emitter's layers. Any
/// admitted camera viewport can keep its simulation visible.
#[cfg(feature = "particles2d")]
pub(crate) fn particle_simulate_2d<C: ParticleSystemComponent<Vec = Vec2>>(
    mut emitters: Emitters2d<'_, C>,
    (cameras, exclusive, screen, ppu, targets): Camera2dInputs<'_>,
    (time, server): SimulateFrameInputs<'_>,
    #[cfg(feature = "physics-2d")] physics: Option<Res<'_, PhysicsWorlds2D>>,
    mut budget: Option<ResMut<'_, VfxBudget>>,
    mut effect_cache: ResMut<'_, CompiledEffectCache>,
    mut outputs: ParticleOutputs<'_>,
) {
    let dt = time.map_or(0.0, |time| time.delta_secs());
    let Some(server) = server else {
        for (_, (_, emitter, _, _)) in emitters.iter_mut() {
            emitter.invalidate_effect();
        }
        return;
    };
    #[cfg(feature = "physics-2d")]
    let collision_world = physics.as_ref().and_then(|worlds| worlds.get(WorldId2D(0)));
    #[cfg(feature = "physics-2d")]
    let collision_provider = collision_world.map(|world| PhysicsCollisionProvider2D { world });
    #[cfg(feature = "physics-2d")]
    let collision_provider = collision_provider
        .as_ref()
        .map(|provider| provider as &dyn CollisionProvider);
    // Without the physics-2d gate there is no 2D collision backend; particles
    // simulate with collision disabled.
    #[cfg(not(feature = "physics-2d"))]
    let collision_provider: Option<&dyn CollisionProvider> = None;
    effect_cache.prune();
    let camera = CameraView2D::resolve(
        cameras
            .iter()
            .filter(|(entity, _, _)| {
                acacia_render2d::ExclusiveCamera2D::admits(exclusive.as_deref(), *entity)
            })
            .map(|(entity, camera, transform)| (entity, *camera, *transform)),
        screen.as_deref(),
        ppu.as_deref(),
        targets.as_deref(),
    );
    for (activity, (entity, emitter, transform, layers)) in emitters.iter_mut() {
        let id = emitter.effect_ref().id();
        let Some(effect) = resolve_effect(&server, id) else {
            emitter.invalidate_effect();
            continue;
        };
        let compiled = effect_cache.get(id, &effect);
        let transform = match transform {
            Some(transform) if activity.is_active() => transform,
            transform => {
                // Not simulated this frame; its effect's settings still apply.
                let transform = transform.map(|t| EmitterTransform::new(t.position, t.rotation));
                emitter.sync_unsimulated(&compiled, transform);
                continue;
            }
        };
        let target = ValidationTarget::new(C::BACKEND, ParticleDimension::D2);
        effect_cache.report_capabilities(id, &effect, target);
        let radius = culling_radius(&*emitter, &compiled, transform.position);
        let (distance, visible) =
            emitter_lod_inputs_2d(camera.as_ref(), transform.position, radius, layers.copied().unwrap_or_default().0);
        let inputs = StepInputs {
            owner: entity,
            transform: EmitterTransform::new(transform.position, transform.rotation),
            seed: emitter.authored_seed(),
            capacity: emitter.capacity_for(compiled.lifecycle.max_particles),
            distance,
            visible,
            budget: budget.as_deref_mut(),
            // 2D emitters have no mesh-surface shape, so no mesh data is needed.
            mesh: None,
            collision: collision_provider,
        };
        emitter.simulate_compiled(&compiled, dt, inputs);
        release_sub_emitters(
            &server,
            &mut effect_cache,
            &mut *emitter,
            &compiled,
            dt,
            target,
            budget.as_deref_mut(),
        );
        publish_emitter_events(
            &mut *emitter,
            entity,
            ParticleDimension::D2,
            &compiled,
            &mut outputs,
        );
    }
}
