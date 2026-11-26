use acacia_ecs::world::World;
use acacia_particles2d::{CpuParticleSystem2D, GpuParticleSystem2D};
use acacia_particles2d_ffi::*;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{
    FfiBool, FfiColor, FfiEntity, FfiParticleSystem, FfiParticleSystemStatus, StatusCode,
};

mod data;

const CPU: u8 = 1;
const GPU: u8 = 2;

const PLAYING: u8 = 0;
const PAUSED: u8 = 1;
const STOPPED: u8 = 2;
const FINISHING: u8 = 3;

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<CpuParticleSystem2D>("CpuParticleSystem2D");
    world.register_component::<GpuParticleSystem2D>("GpuParticleSystem2D");
    world
}

/// Create an entity carrying a default (auto-playing) particle system of
/// `kind`: the setter updates an existing component and never inserts one.
fn create_system(kind: u8) -> FfiEntity {
    let entity = acacia_entity_create();
    acacia_scripting_core::ffi::access::write_world(|world| {
        let id = acacia_core::Entity::from(entity);
        match kind {
            CPU => {
                world.add_component(id, CpuParticleSystem2D::default());
            }
            GPU => {
                world.add_component(id, GpuParticleSystem2D::default());
            }
            _ => panic!("no particle system with backend {kind}"),
        }
    })
    .expect("world pointer set");
    entity
}

fn authored() -> FfiParticleSystem {
    FfiParticleSystem {
        effect: [0; 16],
        seed: 0,
        max_particles: 0,
        sorting_order: 0,
        simulation_speed: 1.0,
        seed_mode: 0,
        auto_play: 1,
        finished_action: 0,
    }
}

fn get(entity: FfiEntity, kind: u8) -> Result<FfiParticleSystem, StatusCode> {
    let mut out = FfiParticleSystem {
        effect: [0; 16],
        seed: 0,
        max_particles: 0,
        sorting_order: 0,
        simulation_speed: 0.0,
        seed_mode: 0,
        auto_play: 0,
        finished_action: 0,
    };
    match acacia_particle_system2d_get(entity, kind, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

fn set(entity: FfiEntity, kind: u8, data: FfiParticleSystem) -> StatusCode {
    acacia_particle_system2d_set(entity, kind, Some(&data))
}

fn status(entity: FfiEntity, kind: u8) -> FfiParticleSystemStatus {
    let mut out = FfiParticleSystemStatus {
        particle_count: u32::MAX,
        pending_emit: u32::MAX,
        playback_time: -1.0,
        state: u8::MAX,
        emitting: u8::MAX,
        alive: u8::MAX,
    };
    let code = acacia_particle_system2d_get_status(entity, kind, Out::from(&mut out));
    assert_eq!(code, StatusCode::Ok);
    out
}

#[test]
fn authored_fields_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = create_system(CPU);
        let data = FfiParticleSystem {
            effect: *uuid::Uuid::new_v4().as_bytes(),
            seed: 77,
            max_particles: 256,
            sorting_order: 4,
            simulation_speed: 2.0,
            finished_action: 1,
            ..authored()
        };
        assert_eq!(set(entity, CPU, data), StatusCode::Ok);
        assert_eq!(get(entity, CPU), Ok(data));
    })
    .expect("no world is bound");
}

#[test]
fn playback_walks_the_lifecycle() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let kind = CPU;
        let entity = create_system(kind);
        let fresh = status(entity, kind);
        assert_eq!(fresh.state, PLAYING, "a default system plays on its own");
        assert_eq!((fresh.emitting, fresh.particle_count), (1, 0));

        assert_eq!(acacia_particle_system2d_pause(entity, kind), StatusCode::Ok);
        assert_eq!(status(entity, kind).state, PAUSED);
        assert_eq!(acacia_particle_system2d_play(entity, kind), StatusCode::Ok);
        assert_eq!(status(entity, kind).state, PLAYING);

        // The default stop lets live particles finish.
        assert_eq!(
            acacia_particle_system2d_stop(entity, kind, 0),
            StatusCode::Ok
        );
        let finishing = status(entity, kind);
        assert_eq!((finishing.state, finishing.emitting), (FINISHING, 0));
        assert_eq!(
            acacia_particle_system2d_stop(entity, kind, 1),
            StatusCode::Ok
        );
        assert_eq!(status(entity, kind).state, STOPPED);
        assert_eq!(
            acacia_particle_system2d_stop(entity, kind, 2),
            StatusCode::InvalidArgument
        );

        assert_eq!(
            acacia_particle_system2d_restart(entity, kind, FfiBool::TRUE),
            StatusCode::Ok
        );
        assert_eq!(status(entity, kind).state, PLAYING);

        // A simulate runs at the next update and leaves the system paused.
        assert_eq!(
            acacia_particle_system2d_simulate(entity, kind, 1.5, FfiBool::FALSE),
            StatusCode::Ok
        );
        for bad in [-1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                acacia_particle_system2d_simulate(entity, kind, bad, FfiBool::TRUE),
                StatusCode::InvalidArgument,
                "{bad}"
            );
        }
    })
    .expect("no world is bound");
}

#[test]
fn set_rejects_invalid_fields() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let kind = CPU;
        let entity = create_system(kind);
        let before = get(entity, kind).expect("system");
        let invalid = [
            FfiParticleSystem {
                seed_mode: 2,
                ..authored()
            },
            FfiParticleSystem {
                auto_play: 2,
                ..authored()
            },
            FfiParticleSystem {
                finished_action: 3,
                ..authored()
            },
            FfiParticleSystem {
                simulation_speed: -1.0,
                ..authored()
            },
            FfiParticleSystem {
                simulation_speed: f32::NAN,
                ..authored()
            },
        ];
        for data in invalid {
            assert_eq!(
                set(entity, kind, data),
                StatusCode::InvalidArgument,
                "{data:?}"
            );
        }
        assert_eq!(get(entity, kind), Ok(before), "nothing was written");
    })
    .expect("no world is bound");
}

#[test]
fn unknown_backends_are_invalid_arguments() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        for kind in [0, 3, u8::MAX] {
            assert_eq!(get(entity, kind), Err(StatusCode::InvalidArgument));
            assert_eq!(
                acacia_particle_system2d_play(entity, kind),
                StatusCode::InvalidArgument
            );
        }
    })
    .expect("no world is bound");
}

#[test]
fn set_never_inserts_a_missing_system() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        assert_eq!(set(entity, CPU, authored()), StatusCode::ComponentNotFound);
        with_world(|world| {
            let id = acacia_core::Entity::from(entity);
            assert!(world.get_component::<CpuParticleSystem2D>(id).is_none());
        });
    })
    .expect("no world is bound");
}
