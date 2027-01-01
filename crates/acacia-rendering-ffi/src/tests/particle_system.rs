use acacia_core::{AssetRef, Entity, Quaternion, Vector3};
use acacia_ecs::{Event, World};
use acacia_ffi_abi::{In, Out};
use acacia_loader::Handle;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{
    FfiColor, FfiParticleEmitParams, FfiParticleParameterValue, FfiParticleSystem, FfiParticleSystemStatus, StatusCode,
};
use acacia_vfx::engine::component_kit::{EmitterCore, ParticleSystemComponent};
use acacia_vfx::{
    ParameterDecl, Particle, ParticleBackend, ParticleEffect, ParticleEmitParams, ParticleFinishedAction,
    ParticleParameterOverrides, ParticleParameters, ParticleParametersMut, ParticleSeedMode, ParticleStopBehavior,
    ParticleSystemState,
};

use super::*;

acacia_vfx::define_particle_events! {
    vec = Vector3,
    dim = "3D",
    death = TestDeathEvent,
    collision = TestCollisionEvent,
    finished = TestFinishedEvent,
    events = TestEvents
}

acacia_vfx::define_particle_system! {
    TestCpuSystem, Vector3, Quaternion, Vector3, "3D", Cpu,
    events = TestEvents
}

acacia_vfx::define_particle_system! {
    TestGpuSystem, Vector3, Quaternion, Vector3, "3D", Gpu,
    events = TestEvents
}

fn meta() -> ParticleSystemMeta {
    ParticleSystemMeta {
        cpu_missing: "missing CPU",
        gpu_missing: "missing GPU",
        unknown_backend: "unknown backend",
    }
}

#[test]
fn authored_state_and_parameter_helpers_preserve_discriminants() {
    assert_eq!(seed_mode_code(ParticleSeedMode::Fixed), 0);
    assert_eq!(seed_mode_code(ParticleSeedMode::Random), 1);

    assert_eq!(state_code(ParticleSystemState::Playing), 0);
    assert_eq!(state_code(ParticleSystemState::Paused), 1);
    assert_eq!(state_code(ParticleSystemState::Stopped), 2);
    assert_eq!(state_code(ParticleSystemState::Finishing), 3);

    let authored = FfiParticleSystem {
        effect: [0; 16],
        seed: 7,
        max_particles: 16,
        sort_order: 2,
        sort_layer: 0,
        simulation_speed: 1.5,
        seed_mode: 0,
        auto_play: 1,
        finished_action: 1,
    };
    let decoded = decode_authored(&authored).expect("valid auto_play=1");
    assert!(decoded.auto_play);

    let bool_param_true = decode_parameter(&FfiParticleParameterValue {
        x: 2.0,
        y: 0.0,
        z: 0.0,
        w: 0.0,
        int_value: 0,
        kind: KIND_BOOL,
    })
    .expect("bool param");
    assert_eq!(bool_param_true, ParameterValue::Bool(true));

    let bool_param_false = decode_parameter(&FfiParticleParameterValue {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 0.0,
        int_value: 0,
        kind: KIND_BOOL,
    })
    .expect("bool param zero");
    assert_eq!(bool_param_false, ParameterValue::Bool(false));
}

#[test]
fn particle_system_stop_clear_and_emit_with_flag_checks_work() {
    let mut world = World::new();
    world.register_component::<TestCpuSystem>("TestCpuSystem");
    world.register_component::<TestGpuSystem>("TestGpuSystem");
    let m = meta();

    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        scope.with_mut(|world| {
            world.add_component(Entity::from(entity), TestCpuSystem::default());
        });

        assert_eq!(
            particle_system_emit::<TestCpuSystem, TestGpuSystem>(&m, entity, CPU, 3),
            StatusCode::Ok
        );
        let valid_params = FfiParticleEmitParams {
            position: Vector3::ONE,
            velocity: Vector3::ZERO,
            color: FfiColor {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
            angular_velocity: Vector3::ZERO,
            rotation: [0.0, 0.0, 0.0, 1.0],
            custom_data: [0.0; 4],
            lifetime: 1.0,
            size: 1.0,
            flags: 1,
        };
        assert_eq!(
            particle_system_emit_with::<TestCpuSystem, TestGpuSystem>(&m, entity, CPU, 2, In::from(&valid_params)),
            StatusCode::Ok
        );

        let bad_params = FfiParticleEmitParams {
            flags: 1 << 10,
            ..valid_params
        };
        assert_eq!(
            particle_system_emit_with::<TestCpuSystem, TestGpuSystem>(&m, entity, CPU, 1, In::from(&bad_params)),
            StatusCode::InvalidArgument
        );

        assert_eq!(
            particle_system_stop::<TestCpuSystem, TestGpuSystem>(&m, entity, CPU, 1),
            StatusCode::Ok
        );
        let mut status = FfiParticleSystemStatus {
            particle_count: u32::MAX,
            pending_emit: u32::MAX,
            sub_emitter_particle_count: u32::MAX,
            playback_time: -1.0,
            state: u8::MAX,
            emitting: u8::MAX,
        };
        assert_eq!(
            particle_system_get_status::<TestCpuSystem, TestGpuSystem>(&m, entity, CPU, Out::from(&mut status)),
            StatusCode::Ok
        );
        assert_eq!(status.state, 2);
        assert_eq!(status.pending_emit, 0);
        assert_eq!(status.particle_count, 0);
        assert_eq!(status.sub_emitter_particle_count, 0);
    })
    .expect("no world is bound");
}

#[test]
fn particle_system_set_rejects_non_finite_and_negative_simulation_speeds() {
    let mut world = World::new();
    world.register_component::<TestCpuSystem>("TestCpuSystem");
    world.register_component::<TestGpuSystem>("TestGpuSystem");
    let m = meta();

    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        scope.with_mut(|world| {
            world.add_component(Entity::from(entity), TestCpuSystem::default());
        });

        let valid = FfiParticleSystem {
            effect: [0; 16],
            seed: 3,
            max_particles: 8,
            sort_order: 1,
            sort_layer: 0,
            simulation_speed: 0.0,
            seed_mode: 0,
            auto_play: 1,
            finished_action: 0,
        };
        assert_eq!(
            particle_system_set::<TestCpuSystem, TestGpuSystem>(&m, entity, CPU, In::from(&valid)),
            StatusCode::Ok
        );

        for bad in [-1.0_f32, f32::NAN, f32::INFINITY] {
            let invalid = FfiParticleSystem {
                simulation_speed: bad,
                ..valid
            };
            assert_eq!(
                particle_system_set::<TestCpuSystem, TestGpuSystem>(&m, entity, CPU, In::from(&invalid)),
                StatusCode::InvalidArgument,
                "simulation_speed={bad:?} must be rejected"
            );
        }

        let mut after = FfiParticleSystem {
            effect: [1; 16],
            seed: 0,
            max_particles: 0,
            sort_order: -1,
            sort_layer: 0,
            simulation_speed: -5.0,
            seed_mode: 9,
            auto_play: 9,
            finished_action: 9,
        };
        assert_eq!(
            particle_system_get::<TestCpuSystem, TestGpuSystem>(&m, entity, CPU, Out::from(&mut after)),
            StatusCode::Ok
        );
        assert_eq!(after.simulation_speed, 0.0);
    })
    .expect("no world is bound");
}

#[test]
fn particle_system_get_parameter_encodes_declared_float_values() {
    let mut world = World::new();
    world.register_component::<TestCpuSystem>("TestCpuSystem");
    world.register_component::<TestGpuSystem>("TestGpuSystem");
    let m = meta();

    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::parameters_mut(&mut effect)
        .push(ParameterDecl::new("intensity", ParameterValue::Float(1.25)));

    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        scope.with_mut(|world| {
            let mut cpu = TestCpuSystem::default();
            system::simulate_step(&mut cpu, &effect, 0.0, Vector3::ZERO, Quaternion::IDENTITY)
                .expect("the step is valid");
            world.add_component(Entity::from(entity), cpu);
        });

        let name = "intensity";
        let mut out = FfiParticleParameterValue {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
            int_value: 0,
            kind: 0,
        };
        // SAFETY: `name` holds `name.len()` readable UTF-8 bytes.
        let status = unsafe {
            particle_system_get_parameter::<TestCpuSystem, TestGpuSystem>(
                &m,
                entity,
                CPU,
                name.as_ptr(),
                name.len() as i32,
                Out::from(&mut out),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.kind, KIND_FLOAT);
        assert_eq!(out.x, 1.25);

        let override_val = FfiParticleParameterValue {
            x: 3.5,
            y: 0.0,
            z: 0.0,
            w: 0.0,
            int_value: 0,
            kind: KIND_FLOAT,
        };
        // SAFETY: `name` holds `name.len()` readable UTF-8 bytes.
        let status = unsafe {
            particle_system_set_parameter::<TestCpuSystem, TestGpuSystem>(
                &m,
                entity,
                CPU,
                name.as_ptr(),
                name.len() as i32,
                In::from(&override_val),
            )
        };
        assert_eq!(status, StatusCode::Ok);

        // SAFETY: `name` holds `name.len()` readable UTF-8 bytes.
        let status = unsafe {
            particle_system_get_parameter::<TestCpuSystem, TestGpuSystem>(
                &m,
                entity,
                CPU,
                name.as_ptr(),
                name.len() as i32,
                Out::from(&mut out),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.kind, KIND_FLOAT);
        assert_eq!(out.x, 3.5);

        assert_eq!(
            particle_system_clear_parameters::<TestCpuSystem, TestGpuSystem>(&m, entity, CPU),
            StatusCode::Ok
        );
        // SAFETY: `name` holds `name.len()` readable UTF-8 bytes.
        let status = unsafe {
            particle_system_get_parameter::<TestCpuSystem, TestGpuSystem>(
                &m,
                entity,
                CPU,
                name.as_ptr(),
                name.len() as i32,
                Out::from(&mut out),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.kind, KIND_FLOAT);
        assert_eq!(out.x, 1.25);
    })
    .expect("no world is bound");
}
