// ---------------------------------------------------------------------------
// Camera-driven LOD distance and frustum visibility
//
// These run the real ECS systems against a `World`, because the thing under
// test is the wiring: that the systems resolve a camera and hand the resulting
// distance / visibility to the simulate step.
// ---------------------------------------------------------------------------

use acacia_binary::binary_value::encode as encode_binary_value;
use crate::parameters::{ParameterDecl, ParameterValue};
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

fn world_fixture(effect_id: AssetId, effect: &ParticleEffect) -> World {
    let mut world = World::new();
    world.register_component::<TestCpuSystem>("TestCpuSystem");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_event::<TestDeathEvent>();
    world.register_event::<TestCollisionEvent>();
    world.register_event::<crate::test_support::events::TestFinishedEvent>();
    world.insert_resource(server_with_loaded_effect(effect_id, effect));
    world.insert_resource(crate::mesh_source::MeshSampleDataCache::new());
    world.insert_resource(CompiledEffectCache::default());
    world.insert_resource(time_with_delta(DT));
    world
}

fn fixture_transform(position: Vector3) -> WorldTransform3D {
    acacia_ecs::engine::world_transform_3d(position.to_glam(), glam::Quat::IDENTITY, glam::Vec3::ONE)
}

fn spawn_fixture(world: &mut World, effect_id: AssetId, position: Vector3) -> Entity {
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
    world.get_component::<TestCpuSystem>(entity).expect("emitter component")
}

#[test]
fn bounding_radius_is_the_distance_to_the_farthest_particle() {
    let mut core = EmitterCore::<Vector3, crate::test_support::events::TestEvents> {
        particles: ParticleBuffer::with_capacity(4),
        ..Default::default()
    };
    core.particles.push(Vector3::new(3.0, 4.0, 0.0), Vector3::ZERO, 1.0);
    core.particles.push(Vector3::new(1.0, 0.0, 0.0), Vector3::ZERO, 1.0);
    assert_eq!(emitter_bounding_radius(&core, Vector3::ZERO), 5.0);
    // Measured from the emitter, not the origin.
    assert_eq!(emitter_bounding_radius(&core, Vector3::new(-3.0, -4.0, 0.0)), 10.0);
    // Local-space particles are measured from the emitter they are stored
    // relative to, wherever it is.
    core.local = true;
    assert_eq!(emitter_bounding_radius(&core, Vector3::new(-3.0, -4.0, 0.0)), 5.0);
    // An emitter that has not spawned yet is a point.
    assert_eq!(
        emitter_bounding_radius(
            &EmitterCore::<Vector3, crate::test_support::events::TestEvents>::default(),
            Vector3::ZERO
        ),
        0.0
    );
}

#[test]
fn gpu_effect_bound_radius_sums_shape_speed_and_gravity() {
    let mut effect = ParticleEffect {
        shape: EmitterShapeDesc::Sphere { radius: 3.0 },
        modifiers: vec![ModifierDesc::Gravity(GravityModifier::new(Vector3::new(0.0, -6.0, 0.0)))],
        ..Default::default()
    };
    effect.initial.speed = ParticleValue::constant(4.0);
    effect.initial.lifetime = ParticleValue::constant(2.0);
    let compiled = CompiledEffect::compile(&effect);
    // 3.0 + 4.0 * 2.0 + 0.5 * 6.0 * 2.0 * 2.0 = 23.0.
    assert_eq!(super::culling::gpu_effect_bound_radius(&compiled), 23.0);
}

#[test]
fn gpu_effect_bound_radius_is_infinite_for_unbounded_effects() {
    use crate::effect::{ForceModifier, InheritModeDesc, InheritVelocityModifier, NoiseModifier, VelocityModifier};

    let mesh_effect = ParticleEffect {
        shape: EmitterShapeDesc::MeshSurface {
            mesh: crate::effect::MeshRef::new(AssetId::new()),
        },
        ..Default::default()
    };
    assert_eq!(
        super::culling::gpu_effect_bound_radius(&CompiledEffect::compile(&mesh_effect)),
        f32::INFINITY
    );

    let variable_gravity = ParticleEffect {
        modifiers: vec![ModifierDesc::Gravity(GravityModifier::new(ParticleValue::range(
            Vector3::ZERO,
            -Vector3::UNIT_Y,
        )))],
        ..Default::default()
    };
    assert_eq!(
        super::culling::gpu_effect_bound_radius(&CompiledEffect::compile(&variable_gravity)),
        f32::INFINITY
    );

    let unbounded_modifiers = [
        ModifierDesc::ForceOverLifetime(ForceModifier::new(Vector3::UNIT_X)),
        ModifierDesc::VelocityOverLifetime(VelocityModifier::new(Vector3::UNIT_X)),
        ModifierDesc::Noise(NoiseModifier::default()),
        ModifierDesc::InheritVelocity(InheritVelocityModifier {
            mode: InheritModeDesc::Initial,
            ..Default::default()
        }),
        ModifierDesc::InheritVelocity(InheritVelocityModifier {
            mode: InheritModeDesc::Current,
            ..Default::default()
        }),
    ];
    for modifier in unbounded_modifiers {
        let effect = ParticleEffect {
            modifiers: vec![modifier],
            ..Default::default()
        };
        assert_eq!(
            super::culling::gpu_effect_bound_radius(&CompiledEffect::compile(&effect)),
            f32::INFINITY
        );
    }

    let mut bound_speed = ParticleEffect {
        parameters: vec![ParameterDecl::new(
            "s",
            ParameterValue::Float(1.0),
        )],
        ..Default::default()
    };
    bound_speed.initial.speed = ParticleValue::binding("s");
    assert_eq!(
        super::culling::gpu_effect_bound_radius(&CompiledEffect::compile(&bound_speed)),
        f32::INFINITY
    );
}
