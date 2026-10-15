use super::*;
use acacia_ecs::world::World;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
#[cfg(feature = "acacia-particles3d")]
use acacia_scripting_core::FfiParticleEmitParams;
use acacia_scripting_core::{
    FfiBool, FfiColor, FfiEntity, FfiParticleSystem, FfiParticleSystemStatus, StatusCode,
};
#[cfg(feature = "acacia-particles2d")]
use acacia_vfx::ParticleSystem2D;
#[cfg(feature = "acacia-particles3d")]
use acacia_vfx::ParticleSystem3D;

mod data;

const D2: u8 = 1;
#[cfg(feature = "acacia-particles3d")]
const D3: u8 = 2;

const PLAYING: u8 = 0;
const PAUSED: u8 = 1;
const STOPPED: u8 = 2;
const FINISHING: u8 = 3;

fn setup_world() -> World {
    let mut world = World::new();
    #[cfg(feature = "acacia-particles3d")]
    world.register_enableable_component::<ParticleSystem3D>("ParticleSystem3D");
    #[cfg(feature = "acacia-particles2d")]
    world.register_enableable_component::<ParticleSystem2D>("ParticleSystem2D");
    world
}

/// Create an entity carrying a default (auto-playing, CPU) particle system
/// of `dimension`: the setter updates an existing component and never
/// inserts one.
fn create_system(dimension: u8) -> FfiEntity {
    let entity = acacia_entity_create();
    acacia_scripting_core::ffi::access::write_world(|world| {
        let id = acacia_core::Entity::from(entity);
        match dimension {
            #[cfg(feature = "acacia-particles3d")]
            D3 => {
                world.add_component(id, ParticleSystem3D::default());
            }
            #[cfg(feature = "acacia-particles2d")]
            D2 => {
                world.add_component(id, ParticleSystem2D::default());
            }
            _ => panic!("no particle system of dimension {dimension} in this build"),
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
        backend: 0,
        seed_mode: 0,
        auto_play: 1,
        finished_action: 0,
    }
}

fn get(entity: FfiEntity, dimension: u8) -> Result<FfiParticleSystem, StatusCode> {
    let mut out = authored();
    match unsafe { acacia_particle_system_get(entity, dimension, &mut out) } {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

fn set(entity: FfiEntity, dimension: u8, data: FfiParticleSystem) -> StatusCode {
    unsafe { acacia_particle_system_set(entity, dimension, &data) }
}

fn status(entity: FfiEntity, dimension: u8) -> FfiParticleSystemStatus {
    let mut out = FfiParticleSystemStatus {
        particle_count: u32::MAX,
        pending_emit: u32::MAX,
        playback_time: f32::NAN,
        state: u8::MAX,
        emitting: u8::MAX,
        alive: u8::MAX,
    };
    let code = unsafe { acacia_particle_system_get_status(entity, dimension, &mut out) };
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
    set_world_ptr(&mut world as *mut World);

    let entity = create_system(D3);
    let uuid = uuid::Uuid::new_v4();
    let data = FfiParticleSystem {
        effect: *uuid.as_bytes(),
        seed: 42,
        max_particles: 512,
        sorting_order: -3,
        simulation_speed: 0.5,
        backend: 1,
        seed_mode: 1,
        auto_play: 0,
        finished_action: 2,
    };
    assert_eq!(set(entity, D3, data), StatusCode::Ok);
    assert_eq!(get(entity, D3), Ok(data));

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles2d")]
fn authored_fields_round_trip_in_2d() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_system(D2);
    let data = FfiParticleSystem {
        effect: *uuid::Uuid::new_v4().as_bytes(),
        seed: 77,
        max_particles: 256,
        sorting_order: 4,
        simulation_speed: 2.0,
        finished_action: 1,
        ..authored()
    };
    assert_eq!(set(entity, D2, data), StatusCode::Ok);
    assert_eq!(get(entity, D2), Ok(data));

    clear_world_ptr();
}

#[test]
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
fn playback_walks_the_lifecycle() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    #[cfg(feature = "acacia-particles3d")]
    let dimension = D3;
    #[cfg(not(feature = "acacia-particles3d"))]
    let dimension = D2;
    let entity = create_system(dimension);
    let fresh = status(entity, dimension);
    assert_eq!(fresh.state, PLAYING, "a default system plays on its own");
    assert_eq!((fresh.emitting, fresh.particle_count), (1, 0));

    assert_eq!(
        acacia_particle_system_pause(entity, dimension),
        StatusCode::Ok
    );
    assert_eq!(status(entity, dimension).state, PAUSED);
    assert_eq!(
        acacia_particle_system_play(entity, dimension),
        StatusCode::Ok
    );
    assert_eq!(status(entity, dimension).state, PLAYING);

    // The default stop lets live particles finish.
    assert_eq!(
        acacia_particle_system_stop(entity, dimension, 0),
        StatusCode::Ok
    );
    let finishing = status(entity, dimension);
    assert_eq!((finishing.state, finishing.emitting), (FINISHING, 0));
    assert_eq!(
        acacia_particle_system_stop(entity, dimension, 1),
        StatusCode::Ok
    );
    assert_eq!(status(entity, dimension).state, STOPPED);
    assert_eq!(
        acacia_particle_system_stop(entity, dimension, 2),
        StatusCode::InvalidArgument
    );

    assert_eq!(
        acacia_particle_system_restart(entity, dimension, FfiBool::TRUE),
        StatusCode::Ok
    );
    assert_eq!(status(entity, dimension).state, PLAYING);

    // A simulate runs at the next update and leaves the system paused.
    assert_eq!(
        acacia_particle_system_simulate(entity, dimension, 1.5, FfiBool::FALSE),
        StatusCode::Ok
    );
    for bad in [-1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            acacia_particle_system_simulate(entity, dimension, bad, FfiBool::TRUE),
            StatusCode::InvalidArgument,
            "{bad}"
        );
    }

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn emit_queues_particles_and_clear_drops_them() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_system(D3);
    assert_eq!(acacia_particle_system_emit(entity, D3, 5), StatusCode::Ok);
    let mut params = no_overrides();
    params.flags = 1 | 4 | 64 | 128;
    params.position.y = 2.0;
    params.lifetime = 0.25;
    assert_eq!(
        unsafe { acacia_particle_system_emit_with(entity, D3, 2, &params) },
        StatusCode::Ok
    );
    assert_eq!(status(entity, D3).pending_emit, 7);

    params.flags = 256;
    assert_eq!(
        unsafe { acacia_particle_system_emit_with(entity, D3, 1, &params) },
        StatusCode::InvalidArgument,
        "unknown override bits are refused"
    );
    assert_eq!(
        unsafe { acacia_particle_system_emit_with(entity, D3, 1, std::ptr::null()) },
        StatusCode::InvalidArgument
    );

    assert_eq!(acacia_particle_system_clear(entity, D3), StatusCode::Ok);
    let cleared = status(entity, D3);
    assert_eq!((cleared.pending_emit, cleared.state), (0, PLAYING));

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn set_keeps_the_runtime_state() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_system(D3);
    assert_eq!(acacia_particle_system_emit(entity, D3, 4), StatusCode::Ok);
    let data = FfiParticleSystem {
        seed: 9,
        auto_play: 0,
        ..authored()
    };
    assert_eq!(set(entity, D3, data), StatusCode::Ok);
    let after = status(entity, D3);
    assert_eq!(
        (after.state, after.pending_emit),
        (PLAYING, 4),
        "auto_play only decides how a new system starts"
    );

    clear_world_ptr();
}

#[test]
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
fn set_rejects_invalid_fields() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    #[cfg(feature = "acacia-particles3d")]
    let dimension = D3;
    #[cfg(not(feature = "acacia-particles3d"))]
    let dimension = D2;
    let entity = create_system(dimension);
    let before = get(entity, dimension).expect("system");
    let invalid = [
        FfiParticleSystem {
            backend: 2,
            ..authored()
        },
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
            set(entity, dimension, data),
            StatusCode::InvalidArgument,
            "{data:?}"
        );
    }
    assert_eq!(get(entity, dimension), Ok(before), "nothing was written");

    clear_world_ptr();
}

#[test]
fn unknown_dimensions_are_invalid_arguments() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    for dimension in [0, 3, u8::MAX] {
        assert_eq!(get(entity, dimension), Err(StatusCode::InvalidArgument));
        assert_eq!(
            acacia_particle_system_play(entity, dimension),
            StatusCode::InvalidArgument
        );
    }

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn the_dimension_picks_the_component() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_system(D3);
    assert_eq!(get(entity, D2), Err(StatusCode::ComponentNotFound));
    assert_eq!(
        acacia_particle_system_play(entity, D2),
        StatusCode::ComponentNotFound
    );

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn bad_targets_are_reported() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let bare = acacia_entity_create();
    assert_eq!(get(bare, D3), Err(StatusCode::ComponentNotFound));
    assert_eq!(
        unsafe { acacia_particle_system_get(bare, D3, std::ptr::null_mut()) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_particle_system_set(bare, D3, std::ptr::null()) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_particle_system_get_status(bare, D3, std::ptr::null_mut()) },
        StatusCode::InvalidArgument
    );

    let dead = create_system(D3);
    acacia_scripting_core::ffi::entity::acacia_entity_destroy(dead);
    assert_eq!(get(dead, D3), Err(StatusCode::EntityDead));
    assert_eq!(
        acacia_particle_system_play(dead, D3),
        StatusCode::EntityDead
    );

    clear_world_ptr();
    assert_eq!(get(FfiEntity(1), D3), Err(StatusCode::InternalError));
}

#[test]
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
fn set_never_inserts_a_missing_system() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    #[cfg(feature = "acacia-particles3d")]
    {
        assert_eq!(set(entity, D3, authored()), StatusCode::ComponentNotFound);
        with_world(|world| {
            let id = acacia_core::Entity::from(entity);
            assert!(world.get_component::<ParticleSystem3D>(id).is_none());
        });
    }
    #[cfg(feature = "acacia-particles2d")]
    {
        assert_eq!(set(entity, D2, authored()), StatusCode::ComponentNotFound);
        with_world(|world| {
            let id = acacia_core::Entity::from(entity);
            assert!(world.get_component::<ParticleSystem2D>(id).is_none());
        });
    }

    clear_world_ptr();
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
    set_world_ptr(&mut world as *mut World);

    let system = create_system(D3);
    let bare = acacia_entity_create();
    let data = FfiParticleSystem {
        seed: 99,
        max_particles: 32,
        ..authored()
    };

    enter_deferred();
    assert_eq!(set(system, D3, data), StatusCode::Ok);
    assert_eq!(acacia_particle_system_emit(system, D3, 3), StatusCode::Ok);
    assert_eq!(set(bare, D3, data), StatusCode::ComponentNotFound);
    // Applied immediately, while the scope is still open.
    assert_eq!(get(system, D3).map(|data| data.seed), Ok(99));
    assert_eq!(status(system, D3).pending_emit, 3);
    exit_deferred();
    crate::domain_commands::flush_domain_commands(&mut world);
    assert_eq!(
        acacia_scripting_core::script_commands::flush_core_commands(&mut world),
        StatusCode::Ok
    );
    assert!(world
        .get_component::<ParticleSystem3D>(acacia_core::Entity::from(bare))
        .is_none());

    clear_world_ptr();
}
