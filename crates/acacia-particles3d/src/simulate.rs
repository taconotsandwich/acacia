use acacia_app::Time;
use acacia_core::engine::ToGlam;
use acacia_core::{Entity, Vector3};
use acacia_ecs::{Active, IncludeInactive, Query, Res, ResMut, WorldTransform3D};
use acacia_loader::AssetServer;
#[cfg(feature = "physics-3d")]
use acacia_physics3d::PhysicsWorld3D;
use acacia_render3d::Camera3D;
use acacia_vfx::VfxBudget;
use acacia_vfx::engine::component_kit::{
    CollisionProvider, CompiledEffectCache, ParticleOutputs, ParticleSystemComponent, SimulationInputs,
    SimulationResources, simulate_particle_system,
};

use crate::culling::{CameraView3D, emitter_lod_inputs_3d};
use crate::events::ParticleEvents3D;
#[cfg(feature = "physics-3d")]
use crate::providers::PhysicsCollisionProvider3D;

type SimulateFrameInputs<'w> = (Option<Res<'w, Time>>, Option<Res<'w, AssetServer>>);

/// The 3D cameras the simulate system derives LOD distance and frustum
/// visibility from, and the one camera that excludes the rest when present.
/// Grouped into one system parameter to keep the signature readable.
type Camera3dInputs<'w> = (
    Query<'w, (Entity, &'static Camera3D, &'static WorldTransform3D), Active>,
    Option<Res<'w, acacia_render3d::ExclusiveCamera3D>>,
);

/// `Update`-phase system: simulate every 3D particle system of type `C` (a
/// GPU one records its frame plan).
///
/// Reads `Res<Time>` for the frame delta and `Res<AssetServer>` to resolve each
/// emitter's [`acacia_vfx::ParticleEffect`]; reads `&WorldTransform3D` for the emitter world
/// position (and rotation, applied to spawned particles). Threads the shared
/// [`VfxBudget`] through each emitter so spawns are globally clamped, and
/// forwards captured [`crate::ParticleDeathEvent3D`]s to the `EventWriter`. Emitters with
/// an unloaded effect are skipped. An emitter that does not simulate this frame
/// (inactive in the hierarchy, disabled, or on a node without a transform)
/// still takes on its effect's parameters and simulation space.
///
/// For a [`MeshSurface`](acacia_vfx::EmitterShapeDesc::MeshSurface) emitter it
/// resolves the referenced mesh through the [`AssetServer`] and builds (once per
/// unique mesh, cached in [`acacia_vfx::engine::component_kit::MeshSampleDataCache`]) the surface-sampling data, then
/// feeds it into the spawn so the emitter spawns ON the mesh surface — the CPU
/// analogue of the GPU prepare path's `resolve_mesh_sample_data` + per-mesh
/// triangle-buffer cache. While the mesh is still loading the data is `None` and
/// the emitter takes the Point fallback, matching the GPU's no-triangles path.
///
/// Reads the active [`Camera3D`] for each emitter's LOD distance and frustum
/// visibility; with no camera in the world every emitter simulates at full LOD
/// and is never culled.
pub(crate) fn particle_simulate_3d<C: ParticleSystemComponent<Vec = Vector3, Events = ParticleEvents3D>>(
    mut emitters: Query<'_, (Entity, &'static mut C, Option<&'static WorldTransform3D>), IncludeInactive>,
    (cameras, exclusive): Camera3dInputs<'_>,
    (time, server): SimulateFrameInputs<'_>,
    #[cfg(feature = "physics-3d")] physics: Option<Res<'_, PhysicsWorld3D>>,
    mut budget: Option<ResMut<'_, VfxBudget>>,
    (mut mesh_cache, mut effect_cache, mesh_source): (
        ResMut<'_, acacia_vfx::engine::component_kit::MeshSampleDataCache>,
        ResMut<'_, CompiledEffectCache>,
        Option<Res<'_, acacia_vfx::engine::component_kit::VfxMeshSource>>,
    ),
    mut outputs: ParticleOutputs<'_, ParticleEvents3D>,
) {
    #[cfg(feature = "physics-3d")]
    let collision_provider = physics.as_ref().map(|world| PhysicsCollisionProvider3D { world });
    #[cfg(feature = "physics-3d")]
    let collision_provider = collision_provider
        .as_ref()
        .map(|provider| provider as &dyn CollisionProvider);
    // Without the physics-3d gate there is no 3D collision backend; particles
    // simulate with collision disabled.
    #[cfg(not(feature = "physics-3d"))]
    let collision_provider: Option<&dyn CollisionProvider> = None;
    let server = server.as_deref();
    if server.is_some() {
        effect_cache.prune();
    }
    let mut resources = SimulationResources {
        server,
        effects: &mut effect_cache,
        budget: budget.as_deref_mut(),
    };
    let camera = server.and_then(|_| {
        CameraView3D::resolve(
            cameras
                .iter()
                .filter(|(entity, _, _)| acacia_render3d::ExclusiveCamera3D::admits(exclusive.as_deref(), *entity))
                .map(|(_, camera, transform)| (camera, transform)),
        )
    });
    let mesh_source = mesh_source.as_deref();
    for (activity, (entity, mut emitter, transform)) in emitters.iter_mut() {
        let dt = time
            .as_ref()
            .and_then(|t| t.clock(emitter.clock()))
            .map_or(0.0, |c| c.delta_secs);
        let mesh_cache = &mut *mesh_cache;
        simulate_particle_system(
            &mut *emitter,
            SimulationInputs {
                owner: entity,
                transform: transform.map(|t| (t.position(), t.rotation())),
                active: activity.is_active(),
                dt,
                collision: collision_provider,
            },
            &mut resources,
            &mut outputs,
            |center, radius| emitter_lod_inputs_3d(camera.as_ref(), center.to_glam(), radius),
            move |mesh| mesh_cache.get_or_build(server?, mesh?, mesh_source?),
        );
    }
}

#[cfg(test)]
#[path = "tests/simulate/mod.rs"]
mod tests;
