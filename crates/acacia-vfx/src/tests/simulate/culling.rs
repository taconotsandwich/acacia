// ---------------------------------------------------------------------------
// Camera-driven LOD distance and frustum visibility
//
// These run the real ECS systems against a `World`, because the thing under
// test is the wiring: that the systems resolve a camera and hand the resulting
// distance / visibility to the simulate step.
// ---------------------------------------------------------------------------

use acacia_binary::binary_value::encode as encode_binary_value;
use acacia_core::AssetRef;
use acacia_ecs::{IntoSystem, System, World};

use crate::test_support::events::{TestCollisionEvent, TestDeathEvent};

/// Frame delta used by every system test below. Exactly representable, so
/// `spawn_rate * DT` lands on a whole number of particles and the LOD band can
/// be read straight off the spawned count: 25 at full rate, 12 in a `factor
/// = 0.5` reduced band, 0 when culled by distance.
const DT: f32 = 0.25;

/// An [`AssetServer`] holding `effect` already `Loaded` under `id`.
///
/// The simulate systems skip any emitter whose effect does not resolve, so a
/// system test cannot use a bare effect value — it has to go through the asset
/// server the way the engine does. Serializing and re-loading the effect is the
/// shortest honest route to a loaded handle.
fn server_with_loaded_effect(id: AssetId, effect: &ParticleEffect) -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(crate::loader::ParticleEffectLoader);
    let value = acacia_binary::to_value(effect).expect("test effect serializes");
    let handle =
        server.load_from_bytes::<ParticleEffect>(id, &encode_binary_value(&value).unwrap());
    assert_eq!(
        handle.state(),
        HandleState::Loaded,
        "test effect must load synchronously: {:?}",
        handle.error()
    );
    server
}

fn time_with_delta(delta_secs: f32) -> Time {
    let mut time = Time::new();
    time.advance_seconds_before_schedule(delta_secs);
    time
}

fn world_fixture(effect_id: AssetId, effect: &ParticleEffect) -> World {
    let mut world = World::new();
    world.register_component::<TestCpuSystem>("TestCpuSystem");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_event::<TestDeathEvent>();
    world.register_event::<TestCollisionEvent>();
    world.register_event::<crate::test_support::events::TestFinishedEvent>();
    world.insert_resource(server_with_loaded_effect(effect_id, effect));
    world.insert_resource(crate::mesh_source::MeshSampleDataCache::new());
    world.insert_resource(CompiledEffectCache::default());
    world.insert_resource(time_with_delta(DT));
    world
}

fn fixture_transform(position: Vec3) -> GlobalTransform3D {
    GlobalTransform3D {
        position,
        ..GlobalTransform3D::identity()
    }
}

fn spawn_fixture(world: &mut World, effect_id: AssetId, position: Vec3) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, TestCpuSystem::from_ref(AssetRef::new(effect_id)));
    world.add_component(entity, fixture_transform(position));
    entity
}

fn run_simulate_fixture(world: &mut World) {
    let mut system = simulate_fixture::<TestCpuSystem>.into_system();
    system.initialize(world);
    system.run(world);
}

fn fixture_emitter(world: &World, entity: Entity) -> acacia_ecs::Borrow<'_, TestCpuSystem> {
    world
        .get_component::<TestCpuSystem>(entity)
        .expect("emitter component")
}

#[test]
fn bounding_radius_is_the_distance_to_the_farthest_particle() {
    let mut core = EmitterCore::<Vec3, crate::test_support::events::TestEvents> {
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
        emitter_bounding_radius(
            &EmitterCore::<Vec3, crate::test_support::events::TestEvents>::default(),
            Vec3::ZERO
        ),
        0.0
    );
}
