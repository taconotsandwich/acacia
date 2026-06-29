//! FFI exports for the `acacia-vfx` particle emitter components.
//!
//! Mirrors the structure of the other component FFIs: a `#[repr(C)]`
//! [`FfiParticleEmitter`] struct carries each emitter's serializable authored
//! fields (`effect`, `backend`, `seed`, `max_particles`, `auto_play`) across the
//! boundary, with `get`/`set` round-tripping the whole struct and dedicated
//! entry points for the playback state machine (`play`/`pause`/`stop`/`restart`),
//! emission (`emit`), and queries (`is_playing`, `get_particle_count`).
//!
//! The emitter stores its effect as a serializable
//! [`AssetRef<ParticleEffect>`](acacia_core::AssetRef) (an id wrapper), *not* a
//! live `Handle`, so the effect field round-trips as raw UUID bytes — the asset
//! system resolves the id into a handle when simulation needs the effect data.

use acacia_core::AssetRef;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};
use acacia_vfx::emitter::ParticleBackend;
#[cfg(feature = "acacia-particles3d")]
use acacia_vfx::emitter::ParticleEmitter;
#[cfg(feature = "acacia-particles2d")]
use acacia_vfx::emitter::ParticleEmitter2D;

/// FFI-safe particle emitter component.
///
/// `backend` is the discriminant of [`ParticleBackend`] (`0 = Cpu`, `1 = Gpu`);
/// `auto_play` is a boolean (`0`/`1`). `effect` holds the effect asset id as 16
/// UUID bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiParticleEmitter {
    pub effect: [u8; 16],
    pub seed: u64,
    pub max_particles: u32,
    pub backend: u8,
    pub auto_play: u8,
}

fn backend_to_u8(backend: ParticleBackend) -> u8 {
    match backend {
        ParticleBackend::Cpu => 0,
        ParticleBackend::Gpu => 1,
    }
}

fn backend_from_u8(value: u8) -> ParticleBackend {
    match value {
        0 => ParticleBackend::Cpu,
        1 => ParticleBackend::Gpu,
        _ => panic!("FfiParticleEmitter.backend must be 0 or 1"),
    }
}

fn validate_particle_emitter(data: &FfiParticleEmitter) -> Result<(), StatusCode> {
    match data.backend {
        0 | 1 => {}
        _ => {
            set_last_error("backend must be 0 or 1");
            return Err(StatusCode::InvalidArgument);
        }
    }
    match data.auto_play {
        0 | 1 => Ok(()),
        _ => {
            set_last_error("auto_play must be 0 or 1");
            Err(StatusCode::InvalidArgument)
        }
    }
}

#[cfg(feature = "acacia-particles3d")]
impl From<&ParticleEmitter> for FfiParticleEmitter {
    fn from(emitter: &ParticleEmitter) -> Self {
        FfiParticleEmitter {
            effect: emitter.effect.to_bytes(),
            seed: emitter.seed,
            max_particles: emitter.max_particles,
            backend: backend_to_u8(emitter.backend),
            auto_play: if emitter.auto_play { 1 } else { 0 },
        }
    }
}

impl FfiParticleEmitter {
    #[cfg(feature = "acacia-particles2d")]
    fn from_2d(emitter: &ParticleEmitter2D) -> Self {
        FfiParticleEmitter {
            effect: emitter.effect.to_bytes(),
            seed: emitter.seed,
            max_particles: emitter.max_particles,
            backend: backend_to_u8(emitter.backend),
            auto_play: if emitter.auto_play { 1 } else { 0 },
        }
    }

    /// Apply the FFI fields onto a component, preserving its live runtime state
    /// (particles, accumulator, playback state). Used by the setter so that
    /// updating authored fields on a live emitter does not wipe simulation.
    #[cfg(feature = "acacia-particles3d")]
    fn apply_to(&self, emitter: &mut ParticleEmitter) {
        emitter.effect = AssetRef::from_bytes(self.effect);
        emitter.seed = self.seed;
        emitter.max_particles = self.max_particles;
        emitter.backend = backend_from_u8(self.backend);
        emitter.auto_play = self.auto_play != 0;
    }

    #[cfg(feature = "acacia-particles2d")]
    fn apply_to_2d(&self, emitter: &mut ParticleEmitter2D) {
        emitter.effect = AssetRef::from_bytes(self.effect);
        emitter.seed = self.seed;
        emitter.max_particles = self.max_particles;
        emitter.backend = backend_from_u8(self.backend);
        emitter.auto_play = self.auto_play != 0;
    }

    #[cfg(feature = "acacia-particles2d")]
    fn into_2d(self) -> ParticleEmitter2D {
        ParticleEmitter2D::from_authored(
            AssetRef::from_bytes(self.effect),
            backend_from_u8(self.backend),
            self.seed,
            self.max_particles,
            self.auto_play != 0,
        )
    }
}

#[cfg(feature = "acacia-particles3d")]
impl From<FfiParticleEmitter> for ParticleEmitter {
    fn from(ffi: FfiParticleEmitter) -> Self {
        // Construct through `from_authored` so the initial playback state is
        // derived from `auto_play` (a fresh emitter authored with
        // `auto_play = 0` must start Stopped, not Playing). The live-update path
        // (`apply_to`) deliberately preserves runtime state and is unaffected.
        ParticleEmitter::from_authored(
            AssetRef::from_bytes(ffi.effect),
            backend_from_u8(ffi.backend),
            ffi.seed,
            ffi.max_particles,
            ffi.auto_play != 0,
        )
    }
}

/// # Safety
///
/// `out` must point to a valid, writable `FfiParticleEmitter`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub unsafe extern "C" fn acacia_particle_emitter_get(
    entity: FfiEntity,
    out: *mut FfiParticleEmitter,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<ParticleEmitter>(e) {
            Some(emitter) => {
                unsafe { *out = FfiParticleEmitter::from(emitter) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no ParticleEmitter");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out` must point to a valid, writable `FfiParticleEmitter`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub unsafe extern "C" fn acacia_particle_emitter_2d_get(
    entity: FfiEntity,
    out: *mut FfiParticleEmitter,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<ParticleEmitter2D>(e) {
            Some(emitter) => {
                unsafe { *out = FfiParticleEmitter::from_2d(emitter) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no ParticleEmitter2D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `data` must point to a valid, readable `FfiParticleEmitter`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub unsafe extern "C" fn acacia_particle_emitter_set(
    entity: FfiEntity,
    data: *const FfiParticleEmitter,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi = unsafe { *data };
    if let Err(status) = validate_particle_emitter(&ffi) {
        return status;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        // Update authored fields in place when the emitter already exists so the
        // live simulation state survives; otherwise insert a fresh component.
        if let Some(emitter) = world.get_component_mut::<ParticleEmitter>(e) {
            ffi.apply_to(emitter);
        } else {
            let emitter: ParticleEmitter = ffi.into();
            world.add_component(e, emitter);
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `data` must point to a valid, readable `FfiParticleEmitter`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub unsafe extern "C" fn acacia_particle_emitter_2d_set(
    entity: FfiEntity,
    data: *const FfiParticleEmitter,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi = unsafe { *data };
    if let Err(status) = validate_particle_emitter(&ffi) {
        return status;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(emitter) = world.get_component_mut::<ParticleEmitter2D>(e) {
            ffi.apply_to_2d(emitter);
        } else {
            world.add_component(e, ffi.into_2d());
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Borrow the entity's [`ParticleEmitter`] mutably and run `f`, mapping the
/// usual liveness / component / world-pointer failures to status codes.
#[cfg(feature = "acacia-particles3d")]
fn with_emitter_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut ParticleEmitter),
{
    match with_world_mut(|world: &mut World| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(emitter) = world.get_component_mut::<ParticleEmitter>(e) else {
            set_last_error("entity has no ParticleEmitter");
            return StatusCode::ComponentNotFound;
        };
        f(emitter);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(feature = "acacia-particles2d")]
fn with_emitter2d_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut ParticleEmitter2D),
{
    match with_world_mut(|world: &mut World| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(emitter) = world.get_component_mut::<ParticleEmitter2D>(e) else {
            set_last_error("entity has no ParticleEmitter2D");
            return StatusCode::ComponentNotFound;
        };
        f(emitter);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Transition the emitter to the playing state.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_play(entity: FfiEntity) -> StatusCode {
    with_emitter_mut(entity, |emitter| emitter.play())
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_play(entity: FfiEntity) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.play())
}

/// Pause the emitter, retaining its live particles.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_pause(entity: FfiEntity) -> StatusCode {
    with_emitter_mut(entity, |emitter| emitter.pause())
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_pause(entity: FfiEntity) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.pause())
}

/// Stop the emitter and clear all live particles.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_stop(entity: FfiEntity) -> StatusCode {
    with_emitter_mut(entity, |emitter| emitter.stop())
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_stop(entity: FfiEntity) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.stop())
}

/// Clear particles, reset playback time, and start playing again.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_restart(entity: FfiEntity) -> StatusCode {
    with_emitter_mut(entity, |emitter| emitter.restart())
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_restart(entity: FfiEntity) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.restart())
}

/// Queue `count` particles to spawn on the next simulate step.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_emit(entity: FfiEntity, count: u32) -> StatusCode {
    with_emitter_mut(entity, |emitter| emitter.emit(count))
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_emit(entity: FfiEntity, count: u32) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.emit(count))
}

/// Clear all live particles from the emitter.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_clear(entity: FfiEntity) -> StatusCode {
    with_emitter_mut(entity, |emitter| emitter.clear())
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_clear(entity: FfiEntity) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.clear())
}

/// # Safety
///
/// `out_playing` must point to a valid, writable `FfiBool`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub unsafe extern "C" fn acacia_particle_emitter_is_playing(
    entity: FfiEntity,
    out_playing: *mut FfiBool,
) -> StatusCode {
    if out_playing.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(emitter) = world.get_component::<ParticleEmitter>(e) else {
            set_last_error("entity has no ParticleEmitter");
            return StatusCode::ComponentNotFound;
        };
        unsafe { *out_playing = FfiBool::from(emitter.is_playing()) };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out_playing` must point to a valid, writable `FfiBool`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub unsafe extern "C" fn acacia_particle_emitter_2d_is_playing(
    entity: FfiEntity,
    out_playing: *mut FfiBool,
) -> StatusCode {
    if out_playing.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(emitter) = world.get_component::<ParticleEmitter2D>(e) else {
            set_last_error("entity has no ParticleEmitter2D");
            return StatusCode::ComponentNotFound;
        };
        unsafe { *out_playing = FfiBool::from(emitter.is_playing()) };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out_count` must point to a valid, writable `u32`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub unsafe extern "C" fn acacia_particle_emitter_get_particle_count(
    entity: FfiEntity,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(emitter) = world.get_component::<ParticleEmitter>(e) else {
            set_last_error("entity has no ParticleEmitter");
            return StatusCode::ComponentNotFound;
        };
        unsafe { *out_count = emitter.particle_count() };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out_count` must point to a valid, writable `u32`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub unsafe extern "C" fn acacia_particle_emitter_2d_get_particle_count(
    entity: FfiEntity,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(emitter) = world.get_component::<ParticleEmitter2D>(e) else {
            set_last_error("entity has no ParticleEmitter2D");
            return StatusCode::ComponentNotFound;
        };
        unsafe { *out_count = emitter.particle_count() };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "acacia-particles3d")]
    use acacia_core::AssetId;
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        #[cfg(feature = "acacia-particles3d")]
        world.register_component::<ParticleEmitter>("ParticleEmitter");
        #[cfg(feature = "acacia-particles2d")]
        world.register_component::<ParticleEmitter2D>("ParticleEmitter2D");
        world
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

        let entity = acacia_entity_create();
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

        let entity = acacia_entity_create();
        let uuid = uuid::Uuid::new_v4();
        let emitter = FfiParticleEmitter {
            effect: *uuid.as_bytes(),
            seed: 77,
            max_particles: 256,
            backend: 0,
            auto_play: 1,
        };

        assert_eq!(
            unsafe {
                acacia_particle_emitter_2d_set(entity, &emitter as *const FfiParticleEmitter)
            },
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
            let emitter = world
                .get_component::<ParticleEmitter2D>(e)
                .expect("emitter");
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

        let entity = acacia_entity_create();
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

        let entity = acacia_entity_create();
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
            let emitter = world.get_component::<ParticleEmitter>(e).expect("emitter");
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
            let emitter = world.get_component::<ParticleEmitter>(e).expect("emitter");
            assert_eq!(emitter.pending_emit(), 0);
        });

        clear_world_ptr();
    }

    #[test]
    #[cfg(feature = "acacia-particles3d")]
    fn set_preserves_runtime_state() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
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
            let emitter = world.get_component::<ParticleEmitter>(e).expect("emitter");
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
                unsafe {
                    acacia_particle_emitter_set(entity, &emitter as *const FfiParticleEmitter)
                },
                StatusCode::InvalidArgument
            );

            emitter.backend = 0;
            emitter.auto_play = 2;
            assert_eq!(
                unsafe {
                    acacia_particle_emitter_set(entity, &emitter as *const FfiParticleEmitter)
                },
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
        let status = unsafe {
            acacia_particle_emitter_get(FfiEntity(1), &mut out as *mut FfiParticleEmitter)
        };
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
        let emitter: ParticleEmitter = ffi.into();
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
        let emitter: ParticleEmitter = ffi.into();
        assert!(!emitter.auto_play);
        assert!(!emitter.is_playing());
        assert_eq!(emitter.state(), acacia_vfx::EmitterState::Stopped);
    }
}
