use super::*;
use acacia_vfx::{ParameterDecl, ParameterValue, Particle, ParticleParameter};

macro_rules! unresolved_transition {
    ($test:ident, $cpu:ty, $gpu:ty, $vec:ty, $simulate:ident, $world:expr) => {
        #[test]
        fn $test() {
            let id = AssetId::new();
            let mut effect = point_effect(0.0, 10.0);
            acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 4;
            acacia_vfx::engine::effect::parameters_mut(&mut effect)
                .push(ParameterDecl::new("scale", ParameterValue::Float(2.0)));
            let mut world = ($world)(id, &effect);
            world.register_component::<$gpu>("GpuParticles");
            let cpu = world.spawn();
            let gpu = world.spawn();
            world.add_component(cpu, <$cpu>::from_ref(AssetRef::new(id)));
            world.add_component(gpu, <$gpu>::from_ref(AssetRef::new(id)));
            world
                .get_component_mut::<$cpu>(cpu)
                .unwrap()
                .parameters_mut()
                .set_float(&ParticleParameter::new("scale"), 3.0)
                .unwrap();
            let update = |world: &mut World| {
                let mut cpu = $simulate::<$cpu>.into_system();
                cpu.initialize(world);
                cpu.run(world);
                let mut gpu = $simulate::<$gpu>.into_system();
                gpu.initialize(world);
                gpu.run(world);
            };
            let particles = [Particle::new(<$vec>::ZERO, <$vec>::ZERO, 10.0); 6];
            for unavailable in [AssetId::NIL, AssetId::new()] {
                update(&mut world);
                assert!(
                    world
                        .get_component::<$gpu>(gpu)
                        .unwrap()
                        .parameters()
                        .has(&ParticleParameter::new("scale"))
                );
                {
                    let mut emitter = world.get_component_mut::<$cpu>(cpu).unwrap();
                    assert_eq!(emitter.set_particles(&particles).unwrap(), 4);
                    emitter.set_effect(AssetRef::new(unavailable));
                    assert_eq!(
                        emitter.parameters().get_float(&ParticleParameter::new("scale")),
                        None,
                        "changed reference is immediate"
                    );
                    assert_eq!(emitter.set_particles(&particles).unwrap(), 0);
                }
                world
                    .get_component_mut::<$gpu>(gpu)
                    .unwrap()
                    .set_effect(AssetRef::new(unavailable));
                update(&mut world);
                {
                    let mut emitter = world.get_component_mut::<$cpu>(cpu).unwrap();
                    assert!(!emitter.parameters().has(&ParticleParameter::new("scale")));
                    emitter.set_max_particles(20);
                    assert_eq!(
                        emitter.set_particles(&particles).unwrap(),
                        0,
                        "override needs a resolved effect"
                    );
                    emitter.set_max_particles(0);
                    emitter.set_effect(AssetRef::new(id));
                }
                {
                    let mut emitter = world.get_component_mut::<$gpu>(gpu).unwrap();
                    assert_eq!(
                        emitter.parameters().get_float(&ParticleParameter::new("scale")),
                        None
                    );
                    assert!(!emitter.parameters().has(&ParticleParameter::new("scale")));
                    emitter.set_effect(AssetRef::new(id));
                }
                update(&mut world);
                assert_eq!(
                    world
                        .get_component::<$cpu>(cpu)
                        .unwrap()
                        .parameters()
                        .get_float(&ParticleParameter::new("scale")),
                    Some(3.0),
                    "authored override survives"
                );
            }
            let next = AssetId::new();
            world
                .get_component_mut::<$cpu>(cpu)
                .unwrap()
                .set_effect(AssetRef::new(next));
            world
                .get_component_mut::<$gpu>(gpu)
                .unwrap()
                .set_effect(AssetRef::new(next));
            update(&mut world);
            acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 2;
            *acacia_vfx::engine::effect::parameters_mut(&mut effect) =
                vec![ParameterDecl::new("next", ParameterValue::Float(5.0))];
            let value = acacia_binary::to_value(&effect).unwrap();
            let handle = world
                .resource_mut::<AssetServer>()
                .load_from_bytes::<ParticleEffect>(next, &encode_binary_value(&value).unwrap());
            assert_eq!(handle.state(), AssetState::Loaded);
            update(&mut world);
            {
                let mut emitter = world.get_component_mut::<$cpu>(cpu).unwrap();
                assert_eq!(emitter.set_particles(&particles).unwrap(), 2);
                assert!(!emitter.parameters().has(&ParticleParameter::new("scale")));
                assert_eq!(
                    emitter.parameters().get_float(&ParticleParameter::new("next")),
                    Some(5.0)
                );
            }
            assert_eq!(
                world
                    .get_component::<$gpu>(gpu)
                    .unwrap()
                    .parameters()
                    .get_float(&ParticleParameter::new("next")),
                Some(5.0)
            );
            world.remove_resource::<AssetServer>();
            update(&mut world);
            assert!(
                !world
                    .get_component::<$cpu>(cpu)
                    .unwrap()
                    .parameters()
                    .has(&ParticleParameter::new("next"))
            );
            assert!(
                !world
                    .get_component::<$gpu>(gpu)
                    .unwrap()
                    .parameters()
                    .has(&ParticleParameter::new("next"))
            );
        }
    };
}

unresolved_transition!(
    unresolved_effect_invalidates_2d_metadata,
    CpuParticleSystem2D,
    GpuParticleSystem2D,
    Vector2,
    particle_simulate_2d,
    |id, effect: &ParticleEffect| world_2d(id, effect, None)
);
