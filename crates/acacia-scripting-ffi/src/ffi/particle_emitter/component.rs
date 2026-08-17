use acacia_core::AssetRef;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_component_or_report, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_vfx::emitter::ParticleBackend;
#[cfg(feature = "acacia-particles2d")]
use acacia_vfx::emitter::ParticleSystem2D;
#[cfg(feature = "acacia-particles3d")]
use acacia_vfx::emitter::ParticleSystem3D;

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
impl From<&ParticleSystem3D> for FfiParticleEmitter {
    fn from(emitter: &ParticleSystem3D) -> Self {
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
    fn from_2d(emitter: &ParticleSystem2D) -> Self {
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
    fn apply_to(&self, emitter: &mut ParticleSystem3D) {
        emitter.effect = AssetRef::from_bytes(self.effect);
        emitter.seed = self.seed;
        emitter.max_particles = self.max_particles;
        emitter.backend = backend_from_u8(self.backend);
        emitter.auto_play = self.auto_play != 0;
    }

    #[cfg(feature = "acacia-particles2d")]
    fn apply_to_2d(&self, emitter: &mut ParticleSystem2D) {
        emitter.effect = AssetRef::from_bytes(self.effect);
        emitter.seed = self.seed;
        emitter.max_particles = self.max_particles;
        emitter.backend = backend_from_u8(self.backend);
        emitter.auto_play = self.auto_play != 0;
    }

    #[cfg(feature = "acacia-particles2d")]
    fn into_2d(self) -> ParticleSystem2D {
        ParticleSystem2D::from_authored(
            AssetRef::from_bytes(self.effect),
            backend_from_u8(self.backend),
            self.seed,
            self.max_particles,
            self.auto_play != 0,
        )
    }
}

#[cfg(feature = "acacia-particles3d")]
impl From<FfiParticleEmitter> for ParticleSystem3D {
    fn from(ffi: FfiParticleEmitter) -> Self {
        // Construct through `from_authored` so the initial playback state is
        // derived from `auto_play` (a fresh emitter authored with
        // `auto_play = 0` must start Stopped, not Playing). The live-update path
        // (`apply_to`) deliberately preserves runtime state and is unaffected.
        ParticleSystem3D::from_authored(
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

    let e = acacia_core::Entity::from(entity);
    read_component_or_report::<ParticleSystem3D, _>(
        e,
        "entity has no ParticleSystem3D",
        |emitter| {
            unsafe { *out = FfiParticleEmitter::from(emitter) };
            StatusCode::Ok
        },
    )
    .unwrap_or_else(|status| status)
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

    let e = acacia_core::Entity::from(entity);
    read_component_or_report::<ParticleSystem2D, _>(
        e,
        "entity has no ParticleSystem2D",
        |emitter| {
            unsafe { *out = FfiParticleEmitter::from_2d(emitter) };
            StatusCode::Ok
        },
    )
    .unwrap_or_else(|status| status)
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
        if let Some(emitter) = world.get_component_mut::<ParticleSystem3D>(e) {
            ffi.apply_to(emitter);
        } else {
            let emitter: ParticleSystem3D = ffi.into();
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
        if let Some(emitter) = world.get_component_mut::<ParticleSystem2D>(e) {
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
