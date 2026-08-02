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
///
/// A macro rather than a function because the 3D and 2D emitter components are
/// deliberately distinct concrete types with no shared trait (the same reason
/// the components themselves come from a macro). Resolution is skipped entirely
/// for the common effect that authors no sub-emitters.
///
/// Must run before the death/collision event drains below: the release reads
/// those buffers.
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
macro_rules! release_sub_emitters {
    ($server:expr, $emitter:expr, $effect:expr, $dt:expr) => {{
        // Reborrow: the caller keeps using its `&mut` emitter after this.
        let emitter = &mut *$emitter;
        let effect = $effect;
        if !effect.sub_emitters.is_empty() || !emitter.sub_emitter_states().is_empty() {
            let resolved: Vec<Option<Arc<ParticleEffect>>> = effect
                .sub_emitters
                .iter()
                .map(|desc| resolve_effect($server, desc.effect.id()))
                .collect();
            let children: Vec<Option<&ParticleEffect>> =
                resolved.iter().map(Option::as_deref).collect();
            emitter.simulate_sub_emitters(effect, &children, $dt);
        }
    }};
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
/// Only emitters that the simulate systems will actually step (those with a
/// matching transform) are accounted, so the accounting set matches the spawn
/// set exactly.
///
/// [`VfxPlugin`]: crate::plugin::VfxPlugin
pub fn vfx_budget_begin_frame(
    budget: Option<ResMut<'_, VfxBudget>>,
    #[cfg(feature = "particles3d")]
    emitters_3d: Query<'_, (&'static ParticleEmitter, &'static GlobalTransform3D), Active>,
    #[cfg(feature = "particles2d")]
    emitters_2d: Query<'_, (&'static ParticleEmitter2D, &'static GlobalTransform2D), Active>,
) {
    let Some(mut budget) = budget else {
        return;
    };
    budget.begin_frame();
    #[cfg(feature = "particles3d")]
    for (emitter, _) in emitters_3d.iter() {
        budget.account(emitter.particle_count());
    }
    #[cfg(feature = "particles2d")]
    for (emitter, _) in emitters_2d.iter() {
        budget.account(emitter.particle_count());
    }
}

// ---------------------------------------------------------------------------
// Frustum culling: see module docs. The vfx crate does not depend on
// `acacia-render`, so the `VisibilityBitset` test against each emitter's
// bounding sphere is not wired here. The *decision* logic lives in
// `budget::should_simulate_while_culled` and is applied inside
// `simulate_emitter`; until a render-integration unit supplies real visibility,
// the systems below pass `visible = true` (emitters always simulate and the LOD
// `far` band is the only distance-based cull).
//
// TODO(render-integration): take `Res<VisibilityBitset>` here, compute each
// emitter's bounding sphere (center = world_pos, radius = max particle
// distance), and pass the tested visibility into `simulate_step_with`.
// ---------------------------------------------------------------------------

#[cfg(feature = "particles3d")]
type Particle3dEventWriters<'w> = (
    EventWriter<'w, ParticleDeathEvent>,
    EventWriter<'w, ParticleCollisionEvent>,
);

/// `Update`-phase system: simulate every 3D CPU particle emitter.
///
/// Reads `Res<Time>` for the frame delta and `Res<AssetServer>` to resolve each
/// emitter's [`ParticleEffect`]; reads `&GlobalTransform3D` for the emitter world
/// position (and rotation, applied to spawned particles). Threads the shared
/// [`VfxBudget`] through each emitter so spawns are globally clamped, and
/// forwards captured [`ParticleDeathEvent`]s to the `EventWriter`. Emitters with
/// an unloaded effect are skipped.
///
/// For a [`MeshSurface`](crate::shape::EmitterShape3D::MeshSurface) emitter it
/// resolves the referenced mesh through the [`AssetServer`] and builds (once per
/// unique mesh, cached in [`MeshSampleDataCache`]) the surface-sampling data, then
/// feeds it into the spawn so the emitter spawns ON the mesh surface — the CPU
/// analogue of the GPU prepare path's `resolve_mesh_sample_data` + per-mesh
/// triangle-buffer cache. While the mesh is still loading the data is `None` and
/// the emitter takes the Point fallback, matching the GPU's no-triangles path.
#[cfg(feature = "particles3d")]
pub fn particle_simulate_3d(
    mut emitters: Query<'_, (&'static mut ParticleEmitter, &'static GlobalTransform3D), Active>,
    time: Option<Res<'_, Time>>,
    server: Option<Res<'_, AssetServer>>,
    #[cfg(feature = "physics-3d")] physics: Option<Res<'_, PhysicsWorld3D>>,
    mut budget: Option<ResMut<'_, VfxBudget>>,
    mut mesh_cache: ResMut<'_, crate::shape::MeshSampleDataCache>,
    (mut death_writer, mut collision_writer): Particle3dEventWriters<'_>,
) {
    let dt = time.map_or(0.0, |time| time.delta_secs());
    let Some(server) = server else {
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
    for (emitter, transform) in emitters.iter_mut() {
        let Some(effect) = resolve_effect(&server, emitter.effect.id()) else {
            continue;
        };
        let rotation = transform.rotation;
        // Resolve + cache the mesh-surface sampling data for a MeshSurface
        // emitter (a no-op `None` for every analytic/point shape). Built once per
        // unique mesh id and reused every frame; `None` while the mesh is still
        // loading, so the shape sampler takes the Point fallback until then
        // (CPU/GPU `MeshSurface`-without-data parity).
        let mesh_data = match &effect.shape {
            crate::effect::EmitterShapeDesc::MeshSurface { mesh } => {
                mesh_cache.get_or_build(&server, mesh.id())
            }
            _ => None,
        };
        // Visibility/distance wiring is a render-integration TODO (see above):
        // always visible, no LOD distance, for now.
        emitter.simulate_step_with_collision(
            &effect,
            dt,
            transform.position,
            move |v: Vec3| rotation * v,
            None,
            true,
            budget.as_deref_mut(),
            mesh_data,
            collision_provider,
        );
        release_sub_emitters!(&server, emitter, &effect, dt);
        if effect.events.death {
            for event in emitter.drain_death_events() {
                death_writer.send(event);
            }
        }
        if effect.events.collision {
            for event in emitter.drain_collision_events() {
                collision_writer.send(event);
            }
        }
    }
}

/// `Update`-phase system: simulate every 2D CPU particle emitter.
///
/// The 2D analogue of [`particle_simulate_3d`], reading `&GlobalTransform2D`
/// for the emitter world position and (scalar) rotation. Spawned particle
/// directions are rotated by that angle in the XY plane.
#[cfg(feature = "particles2d")]
pub fn particle_simulate_2d(
    mut emitters: Query<'_, (&'static mut ParticleEmitter2D, &'static GlobalTransform2D), Active>,
    time: Option<Res<'_, Time>>,
    server: Option<Res<'_, AssetServer>>,
    #[cfg(feature = "physics-2d")] physics: Option<Res<'_, PhysicsWorlds2D>>,
    mut budget: Option<ResMut<'_, VfxBudget>>,
    mut death_writer: EventWriter<'_, ParticleDeathEvent>,
    mut collision_writer: EventWriter<'_, ParticleCollisionEvent>,
) {
    let dt = time.map_or(0.0, |time| time.delta_secs());
    let Some(server) = server else {
        return;
    };
    #[cfg(feature = "physics-2d")]
    let collision_world = physics.as_ref().and_then(|worlds| worlds.get(World2DId(0)));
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
    for (emitter, transform) in emitters.iter_mut() {
        let Some(effect) = resolve_effect(&server, emitter.effect.id()) else {
            continue;
        };
        let (sin, cos) = transform.rotation.sin_cos();
        emitter.simulate_step_with_collision(
            &effect,
            dt,
            transform.position,
            move |v: Vec2| Vec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos),
            None,
            true,
            budget.as_deref_mut(),
            // 2D emitters have no mesh-surface shape, so no mesh data is needed.
            None,
            collision_provider,
        );
        release_sub_emitters!(&server, emitter, &effect, dt);
        if effect.events.death {
            for event in emitter.drain_death_events() {
                death_writer.send(event);
            }
        }
        if effect.events.collision {
            for event in emitter.drain_collision_events() {
                collision_writer.send(event);
            }
        }
    }
}
