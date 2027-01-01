use acacia_app::Time;
use acacia_core::engine::ToGlam;
use acacia_core::{Entity, Vector2};
use acacia_ecs::{Active, IncludeInactive, Query, Res, ResMut, WorldTransform2D};
use acacia_loader::AssetServer;
#[cfg(feature = "physics-2d")]
use acacia_physics2d::{PhysicsWorlds2D, WorldId2D};
use acacia_render2d::engine::PixelPerfectDefaults;
use acacia_render2d::{Camera2D, PixelsPerUnit, Render2DSettings, ScreenSize};
use acacia_vfx::VfxBudget;
use acacia_vfx::engine::component_kit::{
    CollisionProvider, CompiledEffectCache, ParticleOutputs, ParticleSystemComponent, SimulationInputs,
    SimulationResources, simulate_particle_system,
};

use crate::culling::{CameraView2D, emitter_lod_inputs_2d};
use crate::events::ParticleEvents2D;
#[cfg(feature = "physics-2d")]
use crate::providers::PhysicsCollisionProvider2D;

/// The 2D camera state the simulate system derives LOD distance and viewport
/// visibility from. Grouped into one system parameter to keep the signature
/// readable.
type Emitters2d<'w, C> = Query<
    'w,
    (
        Entity,
        &'static mut C,
        Option<&'static WorldTransform2D>,
        Option<&'static acacia_ecs::RenderLayers>,
    ),
    IncludeInactive,
>;

type Camera2dInputs<'w> = (
    Query<'w, (Entity, &'static Camera2D, &'static WorldTransform2D), Active>,
    Option<Res<'w, acacia_render2d::ExclusiveCamera2D>>,
    Option<Res<'w, ScreenSize>>,
    Option<Res<'w, PixelsPerUnit>>,
    Option<Res<'w, PixelPerfectDefaults>>,
    Option<Res<'w, acacia_render::render_texture_asset::AssetTargets>>,
    Option<Res<'w, acacia_gpu::RuntimeRenderTextureRegistry>>,
);

/// The frame clock and asset resolver both simulate systems need before they
/// can step anything. Grouped into one system parameter to keep the signatures
/// within the argument limit.
type SimulateFrameInputs<'w> = (Option<Res<'w, Time>>, Option<Res<'w, AssetServer>>);

/// `Update`-phase system: simulate every 2D particle system of type `C` (a
/// GPU one records its frame plan).
///
/// The 2D analogue of [`particle_simulate_3d`], reading `&WorldTransform2D`
/// for the emitter world position and (scalar) rotation. Spawned particle
/// directions are rotated by that angle in the XY plane.
///
/// LOD follows the nearest admitted camera on the emitter's layers. Any
/// admitted camera viewport can keep its simulation visible.
pub(crate) fn particle_simulate_2d<C: ParticleSystemComponent<Vec = Vector2, Events = ParticleEvents2D>>(
    mut emitters: Emitters2d<'_, C>,
    (cameras, exclusive, screen, ppu, defaults, asset_targets, targets): Camera2dInputs<'_>,
    (time, server): SimulateFrameInputs<'_>,
    #[cfg(feature = "physics-2d")] physics: Option<Res<'_, PhysicsWorlds2D>>,
    mut budget: Option<ResMut<'_, VfxBudget>>,
    mut effect_cache: ResMut<'_, CompiledEffectCache>,
    mut outputs: ParticleOutputs<'_, C::Events>,
) {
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
    let server = server.as_deref();
    if server.is_some() {
        effect_cache.prune();
    }
    let mut resources = SimulationResources {
        server,
        effects: &mut effect_cache,
        budget: budget.as_deref_mut(),
    };
    let settings = Render2DSettings::from_resources(ppu.as_deref(), defaults.as_deref());
    let camera = server.and_then(|_| {
        CameraView2D::resolve(
            cameras
                .iter()
                .filter(|(entity, _, _)| acacia_render2d::ExclusiveCamera2D::admits(exclusive.as_deref(), *entity))
                .map(|(entity, camera, transform)| (entity, *camera, *transform)),
            screen.as_deref(),
            settings,
            asset_targets.as_deref(),
            targets.as_deref(),
        )
    });
    for (activity, (entity, mut emitter, transform, layers)) in emitters.iter_mut() {
        let dt = time
            .as_ref()
            .and_then(|t| t.clock(emitter.clock()))
            .map_or(0.0, |c| c.delta_secs);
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
            |center, radius| {
                emitter_lod_inputs_2d(
                    camera.as_ref(),
                    center.to_glam(),
                    radius,
                    layers.copied().unwrap_or_default().0,
                )
            },
            |_| None,
        );
    }
}

#[cfg(test)]
#[path = "tests/simulate/mod.rs"]
mod tests;
