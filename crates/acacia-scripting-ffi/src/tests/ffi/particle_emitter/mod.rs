use super::*;
#[cfg(feature = "acacia-particles3d")]
use acacia_core::AssetId;
use acacia_ecs::world::World;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};
#[cfg(feature = "acacia-particles2d")]
use acacia_vfx::ParticleSystem2D;
#[cfg(feature = "acacia-particles3d")]
use acacia_vfx::{ParticleBackend, ParticleSystem3D};

fn setup_world() -> World {
    let mut world = World::new();
    #[cfg(feature = "acacia-particles3d")]
    world.register_enableable_component::<ParticleSystem3D>("ParticleSystem3D");
    #[cfg(feature = "acacia-particles2d")]
    world.register_enableable_component::<ParticleSystem2D>("ParticleSystem2D");
    world
}

/// Create an entity carrying a default 3D emitter: the setter updates an
/// existing component and never inserts one.
#[cfg(feature = "acacia-particles3d")]
fn create_emitter_3d() -> FfiEntity {
    let entity = acacia_entity_create();
    acacia_scripting_core::ffi::access::write_world(|world| {
        world.add_component(
            acacia_core::Entity::from(entity),
            ParticleSystem3D::default(),
        );
    })
    .expect("world pointer set");
    entity
}

/// The 2D analogue of [`create_emitter_3d`].
#[cfg(feature = "acacia-particles2d")]
fn create_emitter_2d() -> FfiEntity {
    let entity = acacia_entity_create();
    acacia_scripting_core::ffi::access::write_world(|world| {
        world.add_component(
            acacia_core::Entity::from(entity),
            ParticleSystem2D::default(),
        );
    })
    .expect("world pointer set");
    entity
}

fn empty_ffi() -> FfiParticleEmitter {
    FfiParticleEmitter {
        effect: [0u8; 16],
        seed: 0,
        max_particles: 0,
        backend: 0,
        auto_play: 0,
    }
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn round_trip_authored_fields() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_emitter_3d();
    let uuid = uuid::Uuid::new_v4();
    let emitter = FfiParticleEmitter {
        effect: *uuid.as_bytes(),
        seed: 42,
        max_particles: 512,
        backend: 1,
        auto_play: 0,
    };

    let status =
        unsafe { acacia_particle_emitter_set(entity, &emitter as *const FfiParticleEmitter) };
    assert_eq!(status, StatusCode::Ok);

    let mut out = empty_ffi();
    let status =
        unsafe { acacia_particle_emitter_get(entity, &mut out as *mut FfiParticleEmitter) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(out.effect, *uuid.as_bytes());
    assert_eq!(out.seed, 42);
    assert_eq!(out.max_particles, 512);
    assert_eq!(out.backend, 1);
    assert_eq!(out.auto_play, 0);

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles2d")]
fn round_trip_2d_authored_fields_and_state() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_emitter_2d();
    let uuid = uuid::Uuid::new_v4();
    let emitter = FfiParticleEmitter {
        effect: *uuid.as_bytes(),
        seed: 77,
        max_particles: 256,
        backend: 0,
        auto_play: 1,
    };

    assert_eq!(
        unsafe { acacia_particle_emitter_2d_set(entity, &emitter as *const FfiParticleEmitter) },
        StatusCode::Ok
    );

    let mut out = empty_ffi();
    assert_eq!(
        unsafe { acacia_particle_emitter_2d_get(entity, &mut out as *mut FfiParticleEmitter) },
        StatusCode::Ok
    );
    assert_eq!(out.effect, *uuid.as_bytes());
    assert_eq!(out.seed, 77);
    assert_eq!(out.max_particles, 256);
    assert_eq!(out.backend, 0);
    assert_eq!(out.auto_play, 1);

    let mut playing = FfiBool::FALSE;
    assert_eq!(
        unsafe { acacia_particle_emitter_2d_is_playing(entity, &mut playing as *mut FfiBool) },
        StatusCode::Ok
    );
    assert_eq!(playing, FfiBool::TRUE);
    assert_eq!(acacia_particle_emitter_2d_pause(entity), StatusCode::Ok);
    assert_eq!(
        unsafe { acacia_particle_emitter_2d_is_playing(entity, &mut playing as *mut FfiBool) },
        StatusCode::Ok
    );
    assert_eq!(playing, FfiBool::FALSE);

    assert_eq!(acacia_particle_emitter_2d_emit(entity, 5), StatusCode::Ok);
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        let emitter = world.get_component::<ParticleSystem2D>(e).expect("emitter");
        assert_eq!(
            emitter.pending_emit(),
            5,
            "paused emitters retain queued emission"
        );
    });

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn get_no_component() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let mut out = empty_ffi();
    let status =
        unsafe { acacia_particle_emitter_get(entity, &mut out as *mut FfiParticleEmitter) };
    assert_eq!(status, StatusCode::ComponentNotFound);

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn state_machine_play_pause_stop_restart() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_emitter_3d();
    let mut emitter = empty_ffi();
    emitter.max_particles = 16;
    emitter.auto_play = 1; // start playing so the state machine has somewhere to go.
    let status =
        unsafe { acacia_particle_emitter_set(entity, &emitter as *const FfiParticleEmitter) };
    assert_eq!(status, StatusCode::Ok);

    // Fresh emitter starts playing.
    let mut playing = FfiBool::FALSE;
    let status =
        unsafe { acacia_particle_emitter_is_playing(entity, &mut playing as *mut FfiBool) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(playing, FfiBool::TRUE);

    assert_eq!(acacia_particle_emitter_pause(entity), StatusCode::Ok);
    let status =
        unsafe { acacia_particle_emitter_is_playing(entity, &mut playing as *mut FfiBool) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(playing, FfiBool::FALSE);

    assert_eq!(acacia_particle_emitter_play(entity), StatusCode::Ok);
    let status =
        unsafe { acacia_particle_emitter_is_playing(entity, &mut playing as *mut FfiBool) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(playing, FfiBool::TRUE);

    assert_eq!(acacia_particle_emitter_stop(entity), StatusCode::Ok);
    let status =
        unsafe { acacia_particle_emitter_is_playing(entity, &mut playing as *mut FfiBool) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(playing, FfiBool::FALSE);

    assert_eq!(acacia_particle_emitter_restart(entity), StatusCode::Ok);
    let status =
        unsafe { acacia_particle_emitter_is_playing(entity, &mut playing as *mut FfiBool) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(playing, FfiBool::TRUE);

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn emit_queues_and_clear_resets() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_emitter_3d();
    let mut emitter = empty_ffi();
    emitter.max_particles = 8;
    emitter.auto_play = 1; // playing so emit() queues (it's a no-op while Stopped).
    let status =
        unsafe { acacia_particle_emitter_set(entity, &emitter as *const FfiParticleEmitter) };
    assert_eq!(status, StatusCode::Ok);

    // emit() queues particles for the next simulate step; the live count is
    // still zero until a simulate step runs (no simulate driver in this
    // FFI-only test), so we assert the queue via the component directly.
    assert_eq!(acacia_particle_emitter_emit(entity, 5), StatusCode::Ok);
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        let emitter = world.get_component::<ParticleSystem3D>(e).expect("emitter");
        assert_eq!(emitter.pending_emit(), 5);
    });

    let mut count = u32::MAX;
    let status =
        unsafe { acacia_particle_emitter_get_particle_count(entity, &mut count as *mut u32) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(count, 0);

    assert_eq!(acacia_particle_emitter_clear(entity), StatusCode::Ok);
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        let emitter = world.get_component::<ParticleSystem3D>(e).expect("emitter");
        assert_eq!(emitter.pending_emit(), 0);
    });

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn set_preserves_runtime_state() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = create_emitter_3d();
    let mut emitter = empty_ffi();
    emitter.auto_play = 1; // playing so the emit() below queues.
    assert_eq!(
        unsafe { acacia_particle_emitter_set(entity, &emitter as *const FfiParticleEmitter) },
        StatusCode::Ok
    );
    // Queue some pending emission, then update an authored field via set.
    assert_eq!(acacia_particle_emitter_emit(entity, 3), StatusCode::Ok);
    // A live update (existing component) preserves runtime state, so the
    // emitter stays Playing and the pending queue survives even though the
    // updated FFI struct carries auto_play = 0.
    let mut updated = empty_ffi();
    updated.seed = 99;
    assert_eq!(
        unsafe { acacia_particle_emitter_set(entity, &updated as *const FfiParticleEmitter) },
        StatusCode::Ok
    );
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        let emitter = world.get_component::<ParticleSystem3D>(e).expect("emitter");
        assert_eq!(emitter.seed, 99);
        // Pending emission survived the authored-field update.
        assert_eq!(emitter.pending_emit(), 3);
    });

    clear_world_ptr();
}

#[test]
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
fn set_rejects_invalid_backend_and_auto_play() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let mut emitter = empty_ffi();
    #[cfg(feature = "acacia-particles3d")]
    {
        emitter.backend = 2;
        assert_eq!(
            unsafe { acacia_particle_emitter_set(entity, &emitter as *const FfiParticleEmitter) },
            StatusCode::InvalidArgument
        );

        emitter.backend = 0;
        emitter.auto_play = 2;
        assert_eq!(
            unsafe { acacia_particle_emitter_set(entity, &emitter as *const FfiParticleEmitter) },
            StatusCode::InvalidArgument
        );
    }

    #[cfg(feature = "acacia-particles2d")]
    {
        emitter.auto_play = 0;
        emitter.backend = 9;
        assert_eq!(
            unsafe {
                acacia_particle_emitter_2d_set(entity, &emitter as *const FfiParticleEmitter)
            },
            StatusCode::InvalidArgument
        );
    }

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn get_null_ptr() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let status = unsafe { acacia_particle_emitter_get(entity, std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn get_dead_entity() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

    let mut out = empty_ffi();
    let status =
        unsafe { acacia_particle_emitter_get(entity, &mut out as *mut FfiParticleEmitter) };
    assert_eq!(status, StatusCode::EntityDead);

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn get_no_world() {
    clear_world_ptr();
    let mut out = empty_ffi();
    let status =
        unsafe { acacia_particle_emitter_get(FfiEntity(1), &mut out as *mut FfiParticleEmitter) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn from_ffi_roundtrips_via_component() {
    let id = AssetId::new();
    let ffi = FfiParticleEmitter {
        effect: *id.uuid().as_bytes(),
        seed: 7,
        max_particles: 64,
        backend: 1,
        auto_play: 1,
    };
    let emitter: ParticleSystem3D = ffi.into();
    assert_eq!(emitter.effect.id(), id);
    assert_eq!(emitter.seed, 7);
    assert_eq!(emitter.max_particles, 64);
    assert_eq!(emitter.backend, ParticleBackend::Gpu);
    assert!(emitter.auto_play);
    // auto_play = 1 -> the fresh emitter starts playing.
    assert!(emitter.is_playing());
    let back = FfiParticleEmitter::from(&emitter);
    assert_eq!(back, ffi);
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn from_ffi_auto_play_false_starts_not_playing() {
    // A fresh emitter converted from an FFI struct with auto_play = 0 must
    // NOT auto-start (regression: the conversion used to leave it Playing).
    let id = AssetId::new();
    let ffi = FfiParticleEmitter {
        effect: *id.uuid().as_bytes(),
        seed: 0,
        max_particles: 64,
        backend: 0,
        auto_play: 0,
    };
    let emitter: ParticleSystem3D = ffi.into();
    assert!(!emitter.auto_play);
    assert!(!emitter.is_playing());
    assert_eq!(emitter.state(), acacia_vfx::EmitterState::Stopped);
}

#[test]
#[cfg(feature = "acacia-particles3d")]
fn set_never_inserts_a_missing_emitter() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let mut emitter = empty_ffi();
    emitter.max_particles = 8;
    let status =
        unsafe { acacia_particle_emitter_set(entity, &emitter as *const FfiParticleEmitter) };
    assert_eq!(status, StatusCode::ComponentNotFound);
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        assert!(world.get_component::<ParticleSystem3D>(e).is_none());
    });

    clear_world_ptr();
}

#[test]
#[cfg(feature = "acacia-particles2d")]
fn set_2d_never_inserts_a_missing_emitter() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let emitter = empty_ffi();
    let status =
        unsafe { acacia_particle_emitter_2d_set(entity, &emitter as *const FfiParticleEmitter) };
    assert_eq!(status, StatusCode::ComponentNotFound);
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        assert!(world.get_component::<ParticleSystem2D>(e).is_none());
    });

    clear_world_ptr();
}

/// Inside a deferred script scope, particle writes are in-place mutations of an
/// existing component (no structural change), so they apply immediately; a
/// missing emitter is still reported, and nothing is inserted when the scope
/// is flushed.
#[test]
#[cfg(feature = "acacia-particles3d")]
fn deferred_scope_applies_writes_in_place_and_inserts_nothing() {
    use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};

    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let emitter_entity = create_emitter_3d();
    let bare = acacia_entity_create();
    let mut data = empty_ffi();
    data.seed = 99;
    data.max_particles = 32;
    data.auto_play = 1;

    enter_deferred();
    assert_eq!(
        unsafe { acacia_particle_emitter_set(emitter_entity, &data as *const FfiParticleEmitter) },
        StatusCode::Ok
    );
    assert_eq!(
        acacia_particle_emitter_emit(emitter_entity, 3),
        StatusCode::Ok
    );
    assert_eq!(
        unsafe { acacia_particle_emitter_set(bare, &data as *const FfiParticleEmitter) },
        StatusCode::ComponentNotFound
    );
    // Applied immediately, while the scope is still open.
    with_world(|world| {
        let emitter = world
            .get_component::<ParticleSystem3D>(acacia_core::Entity::from(emitter_entity))
            .expect("emitter");
        assert_eq!(emitter.seed, 99);
        assert_eq!(emitter.max_particles, 32);
    });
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
