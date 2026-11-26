// ---------------------------------------------------------------------------
// Camera-driven LOD distance and frustum visibility
//
// These run the real ECS systems against a `World`, because the thing under
// test is the wiring: that the systems resolve a camera and hand the resulting
// distance / visibility to the simulate step.
// ---------------------------------------------------------------------------

#[cfg(any(feature = "particles3d", feature = "particles2d"))]
use acacia_binary::binary_value::encode as encode_binary_value;
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
use acacia_core::AssetRef;
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
use acacia_ecs::{IntoSystem, System, World};

#[cfg(any(feature = "particles3d", feature = "particles2d"))]
use crate::budget::CullingConfig;
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
use crate::events::{ParticleCollisionEvent, ParticleDeathEvent};
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
use crate::lod::LodConfig;

/// Frame delta used by every system test below. Exactly representable, so
/// `spawn_rate * DT` lands on a whole number of particles and the LOD band can
/// be read straight off the spawned count: 25 at full rate, 12 in a `factor
/// = 0.5` reduced band, 0 when culled by distance.
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
const DT: f32 = 0.25;

/// Spawn rate paired with [`DT`].
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
const RATE: f32 = 100.0;

/// LOD config shared by the band tests.
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
fn bands() -> LodConfig {
    LodConfig {
        near: 20.0,
        far: 50.0,
        factor: 0.5,
    }
}

/// An [`AssetServer`] holding `effect` already `Loaded` under `id`.
///
/// The simulate systems skip any emitter whose effect does not resolve, so a
/// system test cannot use a bare effect value — it has to go through the asset
/// server the way the engine does. Serializing and re-loading the effect is the
/// shortest honest route to a loaded handle.
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
fn server_with_loaded_effect(id: AssetId, effect: &ParticleEffect) -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(crate::loader::ParticleEffectLoader);
    let value = acacia_binary::to_value(effect).expect("test effect serializes");
    let handle = server.load_from_bytes::<ParticleEffect>(id, &encode_binary_value(&value).unwrap());
    assert_eq!(
        handle.state(),
        HandleState::Loaded,
        "test effect must load synchronously: {:?}",
        handle.error()
    );
    server
}

#[cfg(any(feature = "particles3d", feature = "particles2d"))]
fn time_with_delta(delta_secs: f32) -> Time {
    let mut time = Time::new();
    time.advance_seconds_before_schedule(delta_secs);
    time
}

// ---------------------------------------------------------------------------
// 3D
// ---------------------------------------------------------------------------

#[cfg(feature = "particles3d")]
fn world_3d(effect_id: AssetId, effect: &ParticleEffect) -> World {
    let mut world = World::new();
    world.register_component::<CpuParticleSystem3D>("CpuParticleSystem3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Camera3D>("Camera3D");
    world.register_event::<ParticleDeathEvent>();
    world.register_event::<ParticleCollisionEvent>();
    world.register_event::<crate::events::ParticleSystemFinishedEvent>();
    world.insert_resource(server_with_loaded_effect(effect_id, effect));
    world.insert_resource(crate::mesh_source::MeshSampleDataCache::new());
    world.insert_resource(crate::particles3d::mesh::SOURCE);
    world.insert_resource(CompiledEffectCache::default());
    world.insert_resource(time_with_delta(DT));
    world
}

#[cfg(feature = "particles3d")]
fn transform_3d(position: Vec3) -> GlobalTransform3D {
    GlobalTransform3D {
        position,
        ..GlobalTransform3D::identity()
    }
}

/// Add a camera at `position`. An identity rotation looks down **+Z** (the
/// engine's node-forward convention), so `+Z` positions are in view and `-Z`
/// positions are behind the camera.
#[cfg(feature = "particles3d")]
fn spawn_camera_3d(world: &mut World, position: Vec3, camera: Camera3D) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, camera);
    world.add_component(entity, transform_3d(position));
    entity
}

#[cfg(feature = "particles3d")]
fn spawn_emitter_3d(world: &mut World, effect_id: AssetId, position: Vec3) -> Entity {
    let entity = world.spawn();
    world.add_component(
        entity,
        CpuParticleSystem3D::from_ref(AssetRef::new(effect_id)),
    );
    world.add_component(entity, transform_3d(position));
    entity
}

#[cfg(feature = "particles3d")]
fn run_simulate_3d(world: &mut World) {
    let mut system = particle_simulate_3d::<CpuParticleSystem3D>.into_system();
    system.initialize(world);
    system.run(world);
}

#[cfg(feature = "particles3d")]
fn emitter_3d(world: &World, entity: Entity) -> acacia_ecs::Borrow<'_, CpuParticleSystem3D> {
    world
        .get_component::<CpuParticleSystem3D>(entity)
        .expect("emitter component")
}

#[test]
#[cfg(feature = "particles3d")]
fn simulate_3d_lod_bands_follow_camera_distance() {
    // All three emitters sit on the camera's forward axis and inside the
    // frustum, and the effect keeps the default `simulate_off_screen`, so the
    // camera-to-emitter distance is the only input that differs between them.
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    effect.lod = Some(bands());

    let mut world = world_3d(effect_id, &effect);
    spawn_camera_3d(&mut world, Vec3::ZERO, Camera3D::default());
    let full = spawn_emitter_3d(&mut world, effect_id, Vec3::new(0.0, 0.0, 10.0));
    let reduced = spawn_emitter_3d(&mut world, effect_id, Vec3::new(0.0, 0.0, 35.0));
    let culled = spawn_emitter_3d(&mut world, effect_id, Vec3::new(0.0, 0.0, 60.0));
    run_simulate_3d(&mut world);

    assert_eq!(
        emitter_3d(&world, full).particle_count(),
        25,
        "inside `near`: full spawn rate"
    );
    assert_eq!(
        emitter_3d(&world, reduced).particle_count(),
        12,
        "between `near` and `far`: rate scaled by `factor`"
    );
    assert_eq!(
        emitter_3d(&world, culled).particle_count(),
        0,
        "past `far`: no spawns at all"
    );
}

#[test]
#[cfg(feature = "particles3d")]
fn simulate_3d_off_screen_emitter_freezes_when_effect_opts_out() {
    // `simulate_off_screen = false` is the only setting that reads visibility.
    // Both emitters are the same distance from the camera, so only the frustum
    // test can separate them: +Z is in view, -Z is behind the camera.
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    effect.culling = CullingConfig {
        simulate_off_screen: false,
    };

    let mut world = world_3d(effect_id, &effect);
    spawn_camera_3d(&mut world, Vec3::ZERO, Camera3D::default());
    let in_view = spawn_emitter_3d(&mut world, effect_id, Vec3::new(0.0, 0.0, 30.0));
    let behind = spawn_emitter_3d(&mut world, effect_id, Vec3::new(0.0, 0.0, -30.0));
    run_simulate_3d(&mut world);

    assert_eq!(
        emitter_3d(&world, in_view).particle_count(),
        25,
        "a visible emitter simulates normally"
    );
    assert_eq!(
        emitter_3d(&world, behind).particle_count(),
        0,
        "an off-screen emitter that opted out of off-screen simulation spawns nothing"
    );
    assert_eq!(
        emitter_3d(&world, behind).playback_time(),
        0.0,
        "a frozen emitter does not advance its clock"
    );
}

#[test]
#[cfg(feature = "particles3d")]
fn simulate_3d_without_camera_keeps_full_lod_and_never_culls() {
    // The headless / test seam: no camera at all must reproduce the behaviour
    // of a build that never consulted one. The effect is rigged so that any
    // real camera reading would show up — 1000 units out is past `far`, and
    // `simulate_off_screen = false` would freeze the emitter the moment it were
    // reported off-screen.
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    effect.lod = Some(bands());
    effect.culling = CullingConfig {
        simulate_off_screen: false,
    };

    let mut world = world_3d(effect_id, &effect);
    let emitter = spawn_emitter_3d(&mut world, effect_id, Vec3::new(0.0, 0.0, 1000.0));
    run_simulate_3d(&mut world);

    assert_eq!(
        emitter_3d(&world, emitter).particle_count(),
        25,
        "no camera: no LOD distance and never culled"
    );
}

#[test]
#[cfg(feature = "particles3d")]
fn simulate_3d_ignores_disabled_cameras() {
    // A disabled camera is not a camera: the emitter must fall back to the
    // no-camera behaviour rather than being culled by a camera nothing renders.
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    effect.lod = Some(bands());

    let mut world = world_3d(effect_id, &effect);
    let camera = spawn_camera_3d(
        &mut world,
        Vec3::ZERO,
        Camera3D {
            ..Camera3D::default()
        },
    );
    world.set_component_enabled::<Camera3D>(camera, false);
    let emitter = spawn_emitter_3d(&mut world, effect_id, Vec3::new(0.0, 0.0, 1000.0));
    run_simulate_3d(&mut world);

    assert_eq!(emitter_3d(&world, emitter).particle_count(), 25);
}

#[test]
#[cfg(feature = "particles3d")]
fn simulate_3d_measures_distance_from_the_highest_priority_camera() {
    // Two enabled cameras, one 1000 units behind the emitter and one right on
    // top of it. The higher-priority camera is the one whose distance counts —
    // the same rule `frustum_cull_system` uses.
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    effect.lod = Some(bands());

    let mut world = world_3d(effect_id, &effect);
    spawn_camera_3d(
        &mut world,
        Vec3::new(0.0, 0.0, -990.0),
        Camera3D {
            priority: 0,
            ..Camera3D::default()
        },
    );
    spawn_camera_3d(
        &mut world,
        Vec3::new(0.0, 0.0, 5.0),
        Camera3D {
            priority: 10,
            ..Camera3D::default()
        },
    );
    let emitter = spawn_emitter_3d(&mut world, effect_id, Vec3::new(0.0, 0.0, 10.0));
    run_simulate_3d(&mut world);

    assert_eq!(
        emitter_3d(&world, emitter).particle_count(),
        25,
        "5 units from the priority-10 camera is the full band; 1000 from the other would be culled"
    );
}

#[test]
#[cfg(feature = "particles3d")]
fn no_camera_view_is_full_lod_and_visible() {
    assert_eq!(
        emitter_lod_inputs_3d(None, Vec3::new(0.0, 0.0, 1000.0), 0.0),
        (None, true)
    );
}

#[test]
#[cfg(feature = "particles3d")]
fn bounding_radius_is_the_distance_to_the_farthest_particle() {
    let mut core = EmitterCore::<Vec3> {
        particles: ParticleBuffer::with_capacity(4),
        ..Default::default()
    };
    core.particles
        .push(Vec3::new(3.0, 4.0, 0.0), Vec3::ZERO, 1.0);
    core.particles
        .push(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO, 1.0);
    assert_eq!(emitter_bounding_radius(&core, Vec3::ZERO), 5.0);
    // Measured from the emitter, not the origin.
    assert_eq!(
        emitter_bounding_radius(&core, Vec3::new(-3.0, -4.0, 0.0)),
        10.0
    );
    // Local-space particles are measured from the emitter they are stored
    // relative to, wherever it is.
    core.local = true;
    assert_eq!(
        emitter_bounding_radius(&core, Vec3::new(-3.0, -4.0, 0.0)),
        5.0
    );
    // An emitter that has not spawned yet is a point.
    assert_eq!(
        emitter_bounding_radius(&EmitterCore::<Vec3>::default(), Vec3::ZERO),
        0.0
    );
}

// ---------------------------------------------------------------------------
// 2D
// ---------------------------------------------------------------------------

/// `PixelsPerUnit(1.0)` with an 800x600 screen puts the camera viewport at
/// `[-400, 400] x [-300, 300]` world units, so the LOD band distances below
/// (up to 60) all sit comfortably on screen and cannot be confused with a
/// visibility result.
#[cfg(feature = "particles2d")]
fn world_2d(effect_id: AssetId, effect: &ParticleEffect, screen: Option<ScreenSize>) -> World {
    let mut world = World::new();
    world.register_component::<CpuParticleSystem2D>("CpuParticleSystem2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world.register_component::<Camera2D>("Camera2D");
    world.register_event::<ParticleDeathEvent>();
    world.register_event::<ParticleCollisionEvent>();
    world.register_event::<crate::events::ParticleSystemFinishedEvent>();
    world.insert_resource(server_with_loaded_effect(effect_id, effect));
    world.insert_resource(CompiledEffectCache::default());
    world.insert_resource(time_with_delta(DT));
    world.insert_resource(PixelsPerUnit(1.0));
    if let Some(screen) = screen {
        world.insert_resource(screen);
    }
    world
}

#[cfg(feature = "particles2d")]
fn screen_800x600() -> ScreenSize {
    ScreenSize {
        width: 800,
        height: 600,
    }
}

#[cfg(feature = "particles2d")]
fn transform_2d(position: Vec2) -> GlobalTransform2D {
    GlobalTransform2D {
        position,
        ..GlobalTransform2D::identity()
    }
}

#[cfg(feature = "particles2d")]
fn spawn_camera_2d(world: &mut World, position: Vec2) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, Camera2D::default());
    world.add_component(entity, transform_2d(position));
    entity
}

#[cfg(feature = "particles2d")]
fn spawn_emitter_2d(world: &mut World, effect_id: AssetId, position: Vec2) -> Entity {
    let entity = world.spawn();
    world.add_component(
        entity,
        CpuParticleSystem2D::from_ref(AssetRef::new(effect_id)),
    );
    world.add_component(entity, transform_2d(position));
    entity
}

#[cfg(feature = "particles2d")]
fn run_simulate_2d(world: &mut World) {
    let mut system = particle_simulate_2d::<CpuParticleSystem2D>.into_system();
    system.initialize(world);
    system.run(world);
}

#[cfg(feature = "particles2d")]
fn emitter_2d(world: &World, entity: Entity) -> acacia_ecs::Borrow<'_, CpuParticleSystem2D> {
    world
        .get_component::<CpuParticleSystem2D>(entity)
        .expect("emitter component")
}

#[test]
#[cfg(feature = "particles2d")]
fn simulate_2d_lod_bands_follow_camera_distance() {
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    effect.lod = Some(bands());

    let mut world = world_2d(effect_id, &effect, Some(screen_800x600()));
    spawn_camera_2d(&mut world, Vec2::ZERO);
    let full = spawn_emitter_2d(&mut world, effect_id, Vec2::new(10.0, 0.0));
    let reduced = spawn_emitter_2d(&mut world, effect_id, Vec2::new(35.0, 0.0));
    let culled = spawn_emitter_2d(&mut world, effect_id, Vec2::new(60.0, 0.0));
    run_simulate_2d(&mut world);

    assert_eq!(emitter_2d(&world, full).particle_count(), 25);
    assert_eq!(emitter_2d(&world, reduced).particle_count(), 12);
    assert_eq!(emitter_2d(&world, culled).particle_count(), 0);
}

#[test]
#[cfg(feature = "particles2d")]
fn simulate_2d_off_screen_emitter_freezes_when_effect_opts_out() {
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    effect.culling = CullingConfig {
        simulate_off_screen: false,
    };

    let mut world = world_2d(effect_id, &effect, Some(screen_800x600()));
    spawn_camera_2d(&mut world, Vec2::ZERO);
    let on_screen = spawn_emitter_2d(&mut world, effect_id, Vec2::new(100.0, 0.0));
    let off_screen = spawn_emitter_2d(&mut world, effect_id, Vec2::new(1000.0, 0.0));
    run_simulate_2d(&mut world);

    assert_eq!(emitter_2d(&world, on_screen).particle_count(), 25);
    assert_eq!(emitter_2d(&world, off_screen).particle_count(), 0);
}

#[test]
#[cfg(feature = "particles2d")]
fn simulate_2d_culls_against_the_exclusive_camera_only() {
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    effect.culling = CullingConfig {
        simulate_off_screen: false,
    };

    let mut world = world_2d(effect_id, &effect, Some(screen_800x600()));
    spawn_camera_2d(&mut world, Vec2::ZERO);
    let named = spawn_camera_2d(&mut world, Vec2::new(1000.0, 0.0));
    world.insert_resource(acacia_render2d::ExclusiveCamera2D(named));
    let under_named = spawn_emitter_2d(&mut world, effect_id, Vec2::new(1000.0, 0.0));
    let under_other = spawn_emitter_2d(&mut world, effect_id, Vec2::ZERO);
    run_simulate_2d(&mut world);

    assert_eq!(emitter_2d(&world, under_named).particle_count(), 25);
    assert_eq!(emitter_2d(&world, under_other).particle_count(), 0);
}

#[test]
#[cfg(feature = "particles2d")]
fn simulate_2d_without_camera_keeps_full_lod_and_never_culls() {
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    effect.lod = Some(bands());
    effect.culling = CullingConfig {
        simulate_off_screen: false,
    };

    let mut world = world_2d(effect_id, &effect, Some(screen_800x600()));
    let emitter = spawn_emitter_2d(&mut world, effect_id, Vec2::new(1000.0, 0.0));
    run_simulate_2d(&mut world);

    assert_eq!(emitter_2d(&world, emitter).particle_count(), 25);
}

#[test]
#[cfg(feature = "particles2d")]
fn simulate_2d_without_screen_size_does_not_cull() {
    // A defaulted `ScreenSize` is zero, which widens to a one-pixel viewport
    // and would report every emitter in the world off-screen. With no screen
    // size registered the viewport is unknown, so nothing is culled — while the
    // camera distance is still known and still drives LOD.
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    effect.culling = CullingConfig {
        simulate_off_screen: false,
    };

    let mut world = world_2d(effect_id, &effect, None);
    spawn_camera_2d(&mut world, Vec2::ZERO);
    let emitter = spawn_emitter_2d(&mut world, effect_id, Vec2::new(1000.0, 0.0));
    run_simulate_2d(&mut world);

    assert_eq!(emitter_2d(&world, emitter).particle_count(), 25);
}

#[test]
#[cfg(feature = "particles2d")]
fn no_camera_view_2d_is_full_lod_and_visible() {
    assert_eq!(
        emitter_lod_inputs_2d(None, Vec2::new(1000.0, 0.0), 0.0, u32::MAX),
        (None, true)
    );
}

#[test]
#[cfg(feature = "particles2d")]
fn circle_overlaps_rect_includes_the_zero_radius_point_case() {
    let rect = Rect2::new(Vec2::new(-4.0, -3.0), Vec2::new(4.0, 3.0));
    // A not-yet-spawned emitter (radius 0) sitting inside the rect is visible;
    // the strict `Rect2::intersects` overlap test would call it off-screen.
    assert!(circle_overlaps_rect(&rect, Vec2::ZERO, 0.0));
    assert!(!circle_overlaps_rect(&rect, Vec2::new(10.0, 0.0), 0.0));
    // Particles reaching into the viewport keep the emitter alive.
    assert!(circle_overlaps_rect(&rect, Vec2::new(10.0, 0.0), 6.0));
    assert!(!circle_overlaps_rect(&rect, Vec2::new(10.0, 0.0), 5.9));
}

#[test]
#[cfg(feature = "particles2d")]
fn simulate_2d_keeps_emitters_seen_by_each_camera_at_the_nearest_views_lod() {
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    effect.lod = Some(bands());
    effect.culling.simulate_off_screen = false;
    let mut world = world_2d(effect_id, &effect, Some(screen_800x600()));
    world.register_component::<acacia_ecs::RenderLayers>("RenderLayers");
    let first = spawn_camera_2d(&mut world, Vec2::ZERO);
    world.get_component_mut::<Camera2D>(first).unwrap().culling_mask = 1;
    let last = spawn_camera_2d(&mut world, Vec2::new(1000.0, 0.0));
    world.get_component_mut::<Camera2D>(last).unwrap().priority = 1;
    world.get_component_mut::<Camera2D>(last).unwrap().culling_mask = 2;
    let near_first = spawn_emitter_2d(&mut world, effect_id, Vec2::new(10.0, 0.0));
    let near_last = spawn_emitter_2d(&mut world, effect_id, Vec2::new(1005.0, 0.0));
    world.add_component(near_last, acacia_ecs::RenderLayers(2));
    let hidden = spawn_emitter_2d(&mut world, effect_id, Vec2::ZERO);
    world.add_component(hidden, acacia_ecs::RenderLayers(4));
    run_simulate_2d(&mut world);
    assert_eq!(emitter_2d(&world, near_first).particle_count(), 25);
    assert_eq!(emitter_2d(&world, near_last).particle_count(), 25);
    assert_eq!(emitter_2d(&world, hidden).particle_count(), 0);
}
