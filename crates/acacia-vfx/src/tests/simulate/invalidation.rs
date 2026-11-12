use super::*;
use crate::parameters::{ParameterDecl, ParameterValue};

macro_rules! unresolved_transition {
    ($test:ident, $cpu:ty, $gpu:ty, $vec:ty, $simulate:ident, $world:expr) => {
        #[test]
        fn $test() {
            let id = AssetId::new();
            let mut effect = point_effect(0.0, 10.0);
            effect.lifecycle.max_particles = 4;
            effect
                .parameters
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
                .set_parameter("scale", ParameterValue::Float(3.0));
            let update = |world: &mut World| {
                let mut cpu = $simulate::<$cpu>.into_system();
                cpu.initialize(world);
                cpu.run(world);
                let mut gpu = $simulate::<$gpu>.into_system();
                gpu.initialize(world);
                gpu.run(world);
            };
            let particles = [crate::Particle::new(<$vec>::ZERO, <$vec>::ZERO, 10.0); 6];
            for unavailable in [AssetId::NIL, AssetId::new()] {
                update(&mut world);
                assert!(
                    world
                        .get_component::<$gpu>(gpu)
                        .unwrap()
                        .has_parameter("scale")
                );
                {
                    let emitter = world.get_component_mut::<$cpu>(cpu).unwrap();
                    assert_eq!(emitter.write_particles(&particles), 4);
                    emitter.effect = AssetRef::new(unavailable);
                    assert_eq!(
                        emitter.parameter("scale"),
                        None,
                        "changed reference is immediate"
                    );
                    assert_eq!(emitter.write_particles(&particles), 0);
                }
                world.get_component_mut::<$gpu>(gpu).unwrap().effect = AssetRef::new(unavailable);
                update(&mut world);
                {
                    let emitter = world.get_component_mut::<$cpu>(cpu).unwrap();
                    assert!(!emitter.has_parameter("scale"));
                    assert!(emitter.core().declared.is_empty());
                    assert_eq!(emitter.core().effect_max, None);
                    emitter.max_particles = 20;
                    assert_eq!(
                        emitter.write_particles(&particles),
                        0,
                        "override needs a resolved effect"
                    );
                    emitter.max_particles = 0;
                    emitter.effect = AssetRef::new(id);
                }
                {
                    let emitter = world.get_component_mut::<$gpu>(gpu).unwrap();
                    assert_eq!(emitter.parameter("scale"), None);
                    assert!(!emitter.has_parameter("scale"));
                    emitter.effect = AssetRef::new(id);
                }
                update(&mut world);
                assert_eq!(
                    world.get_component::<$cpu>(cpu).unwrap().parameter("scale"),
                    Some(ParameterValue::Float(3.0)),
                    "authored override survives"
                );
            }
            let next = AssetId::new();
            world.get_component_mut::<$cpu>(cpu).unwrap().effect = AssetRef::new(next);
            world.get_component_mut::<$gpu>(gpu).unwrap().effect = AssetRef::new(next);
            update(&mut world);
            effect.lifecycle.max_particles = 2;
            effect.parameters = vec![ParameterDecl::new("next", ParameterValue::Float(5.0))];
            let value = acacia_binary::to_value(&effect).unwrap();
            let handle = world
                .resource_mut::<AssetServer>()
                .load_from_bytes::<ParticleEffect>(next, &encode_binary_value(&value).unwrap());
            assert_eq!(handle.state(), HandleState::Loaded);
            update(&mut world);
            {
                let emitter = world.get_component_mut::<$cpu>(cpu).unwrap();
                assert_eq!(emitter.write_particles(&particles), 2);
                assert!(!emitter.has_parameter("scale"));
                assert_eq!(emitter.parameter("next"), Some(ParameterValue::Float(5.0)));
            }
            assert_eq!(
                world.get_component::<$gpu>(gpu).unwrap().parameter("next"),
                Some(ParameterValue::Float(5.0))
            );
            world.remove_resource::<AssetServer>();
            update(&mut world);
            assert!(
                !world
                    .get_component::<$cpu>(cpu)
                    .unwrap()
                    .has_parameter("next")
            );
            assert!(
                !world
                    .get_component::<$gpu>(gpu)
                    .unwrap()
                    .has_parameter("next")
            );
        }
    };
}

#[cfg(feature = "particles3d")]
unresolved_transition!(
    unresolved_effect_invalidates_3d_metadata,
    CpuParticleSystem3D,
    GpuParticleSystem3D,
    Vec3,
    particle_simulate_3d,
    world_3d
);

#[cfg(feature = "particles2d")]
unresolved_transition!(
    unresolved_effect_invalidates_2d_metadata,
    CpuParticleSystem2D,
    GpuParticleSystem2D,
    Vec2,
    particle_simulate_2d,
    |id, effect: &ParticleEffect| world_2d(id, effect, None)
);
