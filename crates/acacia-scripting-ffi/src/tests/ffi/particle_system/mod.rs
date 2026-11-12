use super::*;
use acacia_ecs::world::World;
#[cfg(feature = "acacia-particles3d")]
use acacia_scripting_core::FfiParticleEmitParams;
use acacia_scripting_core::abi::Out;
#[cfg(feature = "acacia-particles3d")]
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{
    FfiBool, FfiColor, FfiEntity, FfiParticleSystem, FfiParticleSystemStatus, StatusCode,
};
#[cfg(feature = "acacia-particles2d")]
use acacia_vfx::{CpuParticleSystem2D, GpuParticleSystem2D};
#[cfg(feature = "acacia-particles3d")]
use acacia_vfx::{CpuParticleSystem3D, GpuParticleSystem3D};

mod data;

const CPU_2D: u8 = 1;
#[cfg(feature = "acacia-particles3d")]
const CPU_3D: u8 = 2;
#[cfg(feature = "acacia-particles2d")]
const GPU_2D: u8 = 3;
#[cfg(feature = "acacia-particles3d")]
const GPU_3D: u8 = 4;

const PLAYING: u8 = 0;
const PAUSED: u8 = 1;
const STOPPED: u8 = 2;
const FINISHING: u8 = 3;

fn setup_world() -> World {
    let mut world = World::new();
    #[cfg(feature = "acacia-particles3d")]
    {
        world.register_component::<CpuParticleSystem3D>("CpuParticleSystem3D");
        world.register_component::<GpuParticleSystem3D>("GpuParticleSystem3D");
    }
    #[cfg(feature = "acacia-particles2d")]
    {
        world.register_component::<CpuParticleSystem2D>("CpuParticleSystem2D");
        world.register_component::<GpuParticleSystem2D>("GpuParticleSystem2D");
    }
    world
}

/// Create an entity carrying a default (auto-playing) particle system of
/// `kind`: the setter updates an existing component and never inserts one.
fn create_system(kind: u8) -> FfiEntity {
    let entity = acacia_entity_create();
    acacia_scripting_core::ffi::access::write_world(|world| {
        let id = acacia_core::Entity::from(entity);
        match kind {
            #[cfg(feature = "acacia-particles3d")]
            CPU_3D => {
                world.add_component(id, CpuParticleSystem3D::default());
            }
            #[cfg(feature = "acacia-particles3d")]
            GPU_3D => {
                world.add_component(id, GpuParticleSystem3D::default());
            }
            #[cfg(feature = "acacia-particles2d")]
            CPU_2D => {
                world.add_component(id, CpuParticleSystem2D::default());
            }
            #[cfg(feature = "acacia-particles2d")]
            GPU_2D => {
                world.add_component(id, GpuParticleSystem2D::default());
            }
            _ => panic!("no particle system of kind {kind} in this build"),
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
    match acacia_particle_system_get(entity, kind, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

fn set(entity: FfiEntity, kind: u8, data: FfiParticleSystem) -> StatusCode {
    acacia_particle_system_set(entity, kind, Some(&data))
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
    let code = acacia_particle_system_get_status(entity, kind, Out::from(&mut out));
    assert_eq!(code, StatusCode::Ok);
    out
}

#[cfg(feature = "acacia-particles3d")]
fn no_overrides() -> FfiParticleEmitParams {
    FfiParticleEmitParams {
        position: glam::Vec3::ZERO,
        velocity: glam::Vec3::ZERO,
        color: FfiColor {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        },
        lifetime: 0.0,
        size: 0.0,
        rotation: 0.0,
        angular_velocity: 0.0,
        flags: 0,
    }
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn authored_fields_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = create_system(CPU_3D);
        let uuid = uuid::Uuid::new_v4();
        let data = FfiParticleSystem {
            effect: *uuid.as_bytes(),
            seed: 42,
            max_particles: 512,
            sorting_order: -3,
            simulation_speed: 0.5,
            seed_mode: 1,
            auto_play: 0,
            finished_action: 2,
        };
        assert_eq!(set(entity, CPU_3D, data), StatusCode::Ok);
        assert_eq!(get(entity, CPU_3D), Ok(data));
    })
    .expect("no world is bound");
}

#[test]
#[cfg(feature = "acacia-particles2d")]
fn authored_fields_round_trip_in_2d() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = create_system(CPU_2D);
        let data = FfiParticleSystem {
            effect: *uuid::Uuid::new_v4().as_bytes(),
            seed: 77,
            max_particles: 256,
            sorting_order: 4,
            simulation_speed: 2.0,
            finished_action: 1,
            ..authored()
        };
        assert_eq!(set(entity, CPU_2D, data), StatusCode::Ok);
        assert_eq!(get(entity, CPU_2D), Ok(data));
    })
    .expect("no world is bound");
}

#[test]
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
fn playback_walks_the_lifecycle() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        #[cfg(feature = "acacia-particles3d")]
        let kind = CPU_3D;
        #[cfg(not(feature = "acacia-particles3d"))]
        let kind = CPU_2D;
        let entity = create_system(kind);
        let fresh = status(entity, kind);
        assert_eq!(fresh.state, PLAYING, "a default system plays on its own");
        assert_eq!((fresh.emitting, fresh.particle_count), (1, 0));

        assert_eq!(acacia_particle_system_pause(entity, kind), StatusCode::Ok);
        assert_eq!(status(entity, kind).state, PAUSED);
        assert_eq!(acacia_particle_system_play(entity, kind), StatusCode::Ok);
        assert_eq!(status(entity, kind).state, PLAYING);

        // The default stop lets live particles finish.
        assert_eq!(acacia_particle_system_stop(entity, kind, 0), StatusCode::Ok);
        let finishing = status(entity, kind);
        assert_eq!((finishing.state, finishing.emitting), (FINISHING, 0));
        assert_eq!(acacia_particle_system_stop(entity, kind, 1), StatusCode::Ok);
        assert_eq!(status(entity, kind).state, STOPPED);
        assert_eq!(
            acacia_particle_system_stop(entity, kind, 2),
            StatusCode::InvalidArgument
        );

        assert_eq!(
            acacia_particle_system_restart(entity, kind, FfiBool::TRUE),
            StatusCode::Ok
        );
        assert_eq!(status(entity, kind).state, PLAYING);

        // A simulate runs at the next update and leaves the system paused.
        assert_eq!(
            acacia_particle_system_simulate(entity, kind, 1.5, FfiBool::FALSE),
            StatusCode::Ok
        );
        for bad in [-1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                acacia_particle_system_simulate(entity, kind, bad, FfiBool::TRUE),
                StatusCode::InvalidArgument,
                "{bad}"
            );
        }
    })
    .expect("no world is bound");
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn emit_queues_particles_and_clear_drops_them() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = create_system(CPU_3D);
        assert_eq!(
            acacia_particle_system_emit(entity, CPU_3D, 5),
            StatusCode::Ok
        );
        let mut params = no_overrides();
        params.flags = 1 | 4 | 64 | 128;
        params.position.y = 2.0;
        params.lifetime = 0.25;
        assert_eq!(
            acacia_particle_system_emit_with(entity, CPU_3D, 2, Some(&params)),
            StatusCode::Ok
        );
        assert_eq!(status(entity, CPU_3D).pending_emit, 7);

        params.flags = 256;
        assert_eq!(
            acacia_particle_system_emit_with(entity, CPU_3D, 1, Some(&params)),
            StatusCode::InvalidArgument,
            "unknown override bits are refused"
        );
        assert_eq!(
            acacia_particle_system_emit_with(entity, CPU_3D, 1, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "params: null pointer");

        assert_eq!(acacia_particle_system_clear(entity, CPU_3D), StatusCode::Ok);
        let cleared = status(entity, CPU_3D);
        assert_eq!((cleared.pending_emit, cleared.state), (0, PLAYING));
    })
    .expect("no world is bound");
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn set_keeps_the_runtime_state() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = create_system(CPU_3D);
        assert_eq!(
            acacia_particle_system_emit(entity, CPU_3D, 4),
            StatusCode::Ok
        );
        let data = FfiParticleSystem {
            seed: 9,
            auto_play: 0,
            ..authored()
        };
        assert_eq!(set(entity, CPU_3D, data), StatusCode::Ok);
        let after = status(entity, CPU_3D);
        assert_eq!(
            (after.state, after.pending_emit),
            (PLAYING, 4),
            "auto_play only decides how a new system starts"
        );
    })
    .expect("no world is bound");
}

#[test]
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
fn set_rejects_invalid_fields() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        #[cfg(feature = "acacia-particles3d")]
        let kind = CPU_3D;
        #[cfg(not(feature = "acacia-particles3d"))]
        let kind = CPU_2D;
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
fn unknown_system_kinds_are_invalid_arguments() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        for kind in [0, 5, u8::MAX] {
            assert_eq!(get(entity, kind), Err(StatusCode::InvalidArgument));
            assert_eq!(
                acacia_particle_system_play(entity, kind),
                StatusCode::InvalidArgument
            );
        }
    })
    .expect("no world is bound");
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn the_system_kind_picks_the_component() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = create_system(CPU_3D);
        assert_eq!(get(entity, CPU_2D), Err(StatusCode::ComponentNotFound));
        assert_eq!(
            acacia_particle_system_play(entity, CPU_2D),
            StatusCode::ComponentNotFound
        );
        assert_eq!(get(entity, GPU_3D), Err(StatusCode::ComponentNotFound));

        let gpu = create_system(GPU_3D);
        assert_eq!(get(gpu, CPU_3D), Err(StatusCode::ComponentNotFound));
        let data = FfiParticleSystem {
            seed: 5,
            ..authored()
        };
        assert_eq!(set(gpu, GPU_3D, data), StatusCode::Ok);
        assert_eq!(get(gpu, GPU_3D), Ok(data));
        assert_eq!(acacia_particle_system_pause(gpu, GPU_3D), StatusCode::Ok);
        assert_eq!(status(gpu, GPU_3D).state, PAUSED);
    })
    .expect("no world is bound");
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn bad_targets_are_reported() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let bare = acacia_entity_create();
        assert_eq!(get(bare, CPU_3D), Err(StatusCode::ComponentNotFound));
        assert_eq!(
            acacia_particle_system_get(bare, CPU_3D, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            acacia_particle_system_set(bare, CPU_3D, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "data: null pointer");
        assert_eq!(
            acacia_particle_system_get_status(bare, CPU_3D, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");

        let dead = create_system(CPU_3D);
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(dead);
        assert_eq!(get(dead, CPU_3D), Err(StatusCode::EntityDead));
        assert_eq!(
            acacia_particle_system_play(dead, CPU_3D),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
    assert_eq!(get(FfiEntity(1), CPU_3D), Err(StatusCode::InternalError));
}

#[test]
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
fn set_never_inserts_a_missing_system() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        #[cfg(feature = "acacia-particles3d")]
        {
            assert_eq!(
                set(entity, CPU_3D, authored()),
                StatusCode::ComponentNotFound
            );
            with_world(|world| {
                let id = acacia_core::Entity::from(entity);
                assert!(world.get_component::<CpuParticleSystem3D>(id).is_none());
            });
        }
        #[cfg(feature = "acacia-particles2d")]
        {
            assert_eq!(
                set(entity, CPU_2D, authored()),
                StatusCode::ComponentNotFound
            );
            with_world(|world| {
                let id = acacia_core::Entity::from(entity);
                assert!(world.get_component::<CpuParticleSystem2D>(id).is_none());
            });
        }
    })
    .expect("no world is bound");
}

/// Inside a deferred script scope, particle writes are in-place mutations of
/// an existing component (no structural change), so they apply immediately;
/// a missing system is still reported, and nothing is inserted when the
/// scope is flushed.
#[test]
#[cfg(feature = "acacia-particles3d")]
fn deferred_scope_applies_writes_in_place_and_inserts_nothing() {
    use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};

    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let system = create_system(CPU_3D);
        let bare = acacia_entity_create();
        let data = FfiParticleSystem {
            seed: 99,
            max_particles: 32,
            ..authored()
        };

        enter_deferred();
        assert_eq!(set(system, CPU_3D, data), StatusCode::Ok);
        assert_eq!(
            acacia_particle_system_emit(system, CPU_3D, 3),
            StatusCode::Ok
        );
        assert_eq!(set(bare, CPU_3D, data), StatusCode::ComponentNotFound);
        // Applied immediately, while the scope is still open.
        assert_eq!(get(system, CPU_3D).map(|data| data.seed), Ok(99));
        assert_eq!(status(system, CPU_3D).pending_emit, 3);
        exit_deferred();
        scope.with_mut(crate::domain_commands::flush_domain_commands);
        scope.with_mut(|world| {
            assert_eq!(
                acacia_scripting_core::script_commands::flush_core_commands(world),
                StatusCode::Ok
            );
        });
        scope.with_mut(|world| {
            assert!(
                world
                    .get_component::<CpuParticleSystem3D>(acacia_core::Entity::from(bare))
                    .is_none()
            );
        });
    })
    .expect("no world is bound");
}
