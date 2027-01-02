// ---------------------------------------------------------------------------
// Camera-driven LOD distance and frustum visibility
//
// These run the real ECS systems against a `World`, because the thing under
// test is the wiring: that the systems resolve a camera and hand the resulting
// distance / visibility to the simulate step.
// ---------------------------------------------------------------------------

use acacia_binary::binary_value::encode as encode_binary_value;
use acacia_core::AssetRef;

use acacia_vfx::LodConfig;

/// Frame delta used by every system test below. Exactly representable, so
/// `spawn_rate * DT` lands on a whole number of particles and the LOD band can
/// be read straight off the spawned count: 25 at full rate, 12 in a `factor
/// = 0.5` reduced band, 0 when culled by distance.
const DT: f32 = 0.25;

/// Spawn rate paired with [`DT`].
const RATE: f32 = 100.0;

/// LOD config shared by the band tests.
fn bands() -> LodConfig {
    let mut lod = LodConfig::default();
    lod.near = 20.0;
    lod.far = 50.0;
    lod.factor = 0.5;
    lod
}

/// An [`AssetServer`] holding `effect` already `Loaded` under `id`.
///
/// The simulate systems skip any emitter whose effect does not resolve, so a
/// system test cannot use a bare effect value — it has to go through the asset
/// server the way the engine does. Serializing and re-loading the effect is the
/// shortest honest route to a loaded handle.
fn server_with_loaded_effect(id: AssetId, effect: &ParticleEffect) -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(acacia_vfx::engine::component_kit::ParticleEffectLoader);
    let value = acacia_binary::to_value(effect).expect("test effect serializes");
    let handle = server.load_from_bytes::<ParticleEffect>(id, &encode_binary_value(&value).unwrap());
    assert_eq!(
        handle.state(),
        AssetState::Loaded,
        "test effect must load synchronously: {:?}",
        acacia_loader::engine::handle_error(&handle)
    );
    server
}

fn time_with_delta(delta_secs: f32) -> Time {
    let mut time = acacia_app::engine::TimeState::new().into_time();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(delta_secs);
    time
}

fn world_3d(effect_id: AssetId, effect: &ParticleEffect) -> World {
    let mut world = World::new();
    world.register_component::<CpuParticleSystem3D>("CpuParticleSystem3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<Camera3D>("Camera3D");
    world.register_event::<ParticleDeathEvent3D>();
    world.register_event::<ParticleCollisionEvent3D>();
    world.register_event::<crate::ParticleSystemFinishedEvent3D>();
    world.insert_resource(server_with_loaded_effect(effect_id, effect));
    world.insert_resource(acacia_vfx::engine::component_kit::MeshSampleDataCache::new());
    world.insert_resource(crate::mesh::SOURCE);
    world.insert_resource(CompiledEffectCache::default());
    world.insert_resource(time_with_delta(DT));
    world
}

fn transform_3d(position: Vector3) -> WorldTransform3D {
    acacia_ecs::engine::world_transform_3d(position.to_glam(), glam::Quat::IDENTITY, glam::Vec3::ONE)
}

/// Add a camera at `position`. An identity rotation looks down **+Z** (the
/// engine's node-forward convention), so `+Z` positions are in view and `-Z`
/// positions are behind the camera.
fn spawn_camera_3d(world: &mut World, position: Vector3, camera: Camera3D) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, camera);
    world.add_component(entity, transform_3d(position));
    entity
}

fn spawn_emitter_3d(world: &mut World, effect_id: AssetId, position: Vector3) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, CpuParticleSystem3D::from_ref(AssetRef::new(effect_id)));
    world.add_component(entity, transform_3d(position));
    entity
}

fn run_simulate_3d(world: &mut World) {
    let mut system = particle_simulate_3d::<CpuParticleSystem3D>.into_system();
    system.initialize(world);
    system.run(world);
}

fn emitter_3d(world: &World, entity: Entity) -> acacia_ecs::Borrow<'_, CpuParticleSystem3D> {
    world
        .get_component::<CpuParticleSystem3D>(entity)
        .expect("emitter component")
}

#[test]
fn simulate_3d_lod_bands_follow_camera_distance() {
    // All three emitters sit on the camera's forward axis and inside the
    // frustum, and the effect keeps the default `simulate_off_screen`, so the
    // camera-to-emitter distance is the only input that differs between them.
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    *acacia_vfx::engine::effect::lod_mut(&mut effect) = Some(bands());

    let mut world = world_3d(effect_id, &effect);
    spawn_camera_3d(&mut world, Vector3::ZERO, Camera3D::default());
    let full = spawn_emitter_3d(&mut world, effect_id, Vector3::new(0.0, 0.0, 10.0));
    let reduced = spawn_emitter_3d(&mut world, effect_id, Vector3::new(0.0, 0.0, 35.0));
    let culled = spawn_emitter_3d(&mut world, effect_id, Vector3::new(0.0, 0.0, 60.0));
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
fn simulate_3d_off_screen_emitter_freezes_when_effect_opts_out() {
    // `simulate_off_screen = false` is the only setting that reads visibility.
    // Both emitters are the same distance from the camera, so only the frustum
    // test can separate them: +Z is in view, -Z is behind the camera.
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    acacia_vfx::engine::effect::culling_mut(&mut effect).simulate_off_screen = false;

    let mut world = world_3d(effect_id, &effect);
    spawn_camera_3d(&mut world, Vector3::ZERO, Camera3D::default());
    let in_view = spawn_emitter_3d(&mut world, effect_id, Vector3::new(0.0, 0.0, 30.0));
    let behind = spawn_emitter_3d(&mut world, effect_id, Vector3::new(0.0, 0.0, -30.0));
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
fn simulate_3d_without_camera_keeps_full_lod_and_never_culls() {
    // The headless / test seam: no camera at all must reproduce the behaviour
    // of a build that never consulted one. The effect is rigged so that any
    // real camera reading would show up — 1000 units out is past `far`, and
    // `simulate_off_screen = false` would freeze the emitter the moment it were
    // reported off-screen.
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    *acacia_vfx::engine::effect::lod_mut(&mut effect) = Some(bands());
    acacia_vfx::engine::effect::culling_mut(&mut effect).simulate_off_screen = false;

    let mut world = world_3d(effect_id, &effect);
    let emitter = spawn_emitter_3d(&mut world, effect_id, Vector3::new(0.0, 0.0, 1000.0));
    run_simulate_3d(&mut world);

    assert_eq!(
        emitter_3d(&world, emitter).particle_count(),
        25,
        "no camera: no LOD distance and never culled"
    );
}

#[test]
fn simulate_3d_ignores_disabled_cameras() {
    // A disabled camera is not a camera: the emitter must fall back to the
    // no-camera behaviour rather than being culled by a camera nothing renders.
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    *acacia_vfx::engine::effect::lod_mut(&mut effect) = Some(bands());

    let mut world = world_3d(effect_id, &effect);
    let camera = spawn_camera_3d(&mut world, Vector3::ZERO, Camera3D::default());
    world.set_component_enabled::<Camera3D>(camera, false);
    let emitter = spawn_emitter_3d(&mut world, effect_id, Vector3::new(0.0, 0.0, 1000.0));
    run_simulate_3d(&mut world);

    assert_eq!(emitter_3d(&world, emitter).particle_count(), 25);
}

#[test]
fn simulate_3d_measures_distance_from_the_highest_priority_camera() {
    // Two enabled cameras, one 1000 units behind the emitter and one right on
    // top of it. The higher-priority camera is the one whose distance counts —
    // the same rule `frustum_cull_system` uses.
    let effect_id = AssetId::new();
    let mut effect = point_effect(RATE, 10.0);
    *acacia_vfx::engine::effect::lod_mut(&mut effect) = Some(bands());

    let mut world = world_3d(effect_id, &effect);
    spawn_camera_3d(
        &mut world,
        Vector3::new(0.0, 0.0, -990.0),
        Camera3D::default().with_priority(0),
    );
    spawn_camera_3d(
        &mut world,
        Vector3::new(0.0, 0.0, 5.0),
        Camera3D::default().with_priority(10),
    );
    let emitter = spawn_emitter_3d(&mut world, effect_id, Vector3::new(0.0, 0.0, 10.0));
    run_simulate_3d(&mut world);

    assert_eq!(
        emitter_3d(&world, emitter).particle_count(),
        25,
        "5 units from the priority-10 camera is the full band; 1000 from the other would be culled"
    );
}

#[test]
fn no_camera_view_is_full_lod_and_visible() {
    assert_eq!(
        emitter_lod_inputs_3d(None, Vector3::new(0.0, 0.0, 1000.0).to_glam(), 0.0),
        (None, true)
    );
}
