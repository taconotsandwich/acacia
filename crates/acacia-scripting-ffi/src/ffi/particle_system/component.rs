use acacia_core::AssetRef;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, FfiParticleSystem, FfiParticleSystemStatus, StatusCode};
use acacia_vfx::{EmitterState, FinishedAction, ParticleBackend, SeedMode};

use super::access::{null_pointer, with_particle_system};

fn backend_code(backend: ParticleBackend) -> u8 {
    match backend {
        ParticleBackend::Cpu => 0,
        _ => 1,
    }
}

fn seed_mode_code(mode: SeedMode) -> u8 {
    match mode {
        SeedMode::Fixed => 0,
        _ => 1,
    }
}

fn finished_action_code(action: FinishedAction) -> u8 {
    match action {
        FinishedAction::None => 0,
        FinishedAction::Disable => 1,
        _ => 2,
    }
}

fn state_code(state: EmitterState) -> u8 {
    match state {
        EmitterState::Playing => 0,
        EmitterState::Paused => 1,
        EmitterState::Stopped => 2,
        _ => 3,
    }
}

/// The authored fields an [`FfiParticleSystem`] carries, decoded and
/// checked.
struct Authored {
    effect: AssetRef<acacia_vfx::ParticleEffect>,
    seed: u64,
    max_particles: u32,
    sorting_order: i32,
    simulation_speed: f32,
    backend: ParticleBackend,
    seed_mode: SeedMode,
    auto_play: bool,
    finished_action: FinishedAction,
}

fn invalid(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

impl Authored {
    fn decode(data: &FfiParticleSystem) -> Result<Self, StatusCode> {
        let backend = match data.backend {
            0 => ParticleBackend::Cpu,
            1 => ParticleBackend::Gpu,
            _ => return Err(invalid("backend must be 0 (Cpu) or 1 (Gpu)")),
        };
        let seed_mode = match data.seed_mode {
            0 => SeedMode::Fixed,
            1 => SeedMode::Random,
            _ => return Err(invalid("seed_mode must be 0 (Fixed) or 1 (Random)")),
        };
        let finished_action = match data.finished_action {
            0 => FinishedAction::None,
            1 => FinishedAction::Disable,
            2 => FinishedAction::Destroy,
            _ => {
                return Err(invalid(
                    "finished_action must be 0 (None), 1 (Disable) or 2 (Destroy)",
                ))
            }
        };
        let auto_play = match data.auto_play {
            0 => false,
            1 => true,
            _ => return Err(invalid("auto_play must be 0 or 1")),
        };
        if !data.simulation_speed.is_finite() || data.simulation_speed < 0.0 {
            return Err(invalid("simulation_speed must be finite and not negative"));
        }
        Ok(Self {
            effect: AssetRef::from_bytes(data.effect),
            seed: data.seed,
            max_particles: data.max_particles,
            sorting_order: data.sorting_order,
            simulation_speed: data.simulation_speed,
            backend,
            seed_mode,
            auto_play,
            finished_action,
        })
    }
}

/// Copy the authored fields of a particle system (either dimension).
macro_rules! encode_system {
    ($system:expr) => {
        FfiParticleSystem {
            effect: $system.effect.to_bytes(),
            seed: $system.seed,
            max_particles: $system.max_particles,
            sorting_order: $system.sorting_order,
            simulation_speed: $system.simulation_speed,
            backend: backend_code($system.backend),
            seed_mode: seed_mode_code($system.seed_mode),
            auto_play: u8::from($system.auto_play),
            finished_action: finished_action_code($system.finished_action),
        }
    };
}

/// Read a particle system's authored fields.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiParticleSystem`.
#[no_mangle]
pub unsafe extern "C" fn acacia_particle_system_get(
    entity: FfiEntity,
    dimension: u8,
    out: *mut FfiParticleSystem,
) -> StatusCode {
    if out.is_null() {
        return null_pointer();
    }
    with_particle_system!(read_component_or_report, entity, dimension, |system| {
        unsafe { *out = encode_system!(system) };
        StatusCode::Ok
    })
}

/// Update a particle system's authored fields in place, keeping its live
/// particles and playback. Never inserts the component: a missing system is
/// reported.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiParticleSystem`.
#[no_mangle]
pub unsafe extern "C" fn acacia_particle_system_set(
    entity: FfiEntity,
    dimension: u8,
    data: *const FfiParticleSystem,
) -> StatusCode {
    if data.is_null() {
        return null_pointer();
    }
    let authored = match Authored::decode(unsafe { &*data }) {
        Ok(authored) => authored,
        Err(status) => return status,
    };
    with_particle_system!(write_component_or_report, entity, dimension, |system| {
        system.effect = authored.effect;
        system.seed = authored.seed;
        system.max_particles = authored.max_particles;
        system.sorting_order = authored.sorting_order;
        system.simulation_speed = authored.simulation_speed;
        system.backend = authored.backend;
        system.seed_mode = authored.seed_mode;
        system.auto_play = authored.auto_play;
        system.finished_action = authored.finished_action;
        StatusCode::Ok
    })
}

/// Read a particle system's state, live particle count and playback time.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiParticleSystemStatus`.
#[no_mangle]
pub unsafe extern "C" fn acacia_particle_system_get_status(
    entity: FfiEntity,
    dimension: u8,
    out: *mut FfiParticleSystemStatus,
) -> StatusCode {
    if out.is_null() {
        return null_pointer();
    }
    with_particle_system!(read_component_or_report, entity, dimension, |system| {
        let status = FfiParticleSystemStatus {
            particle_count: system.particle_count(),
            pending_emit: system.pending_emit(),
            playback_time: system.playback_time(),
            state: state_code(system.state()),
            emitting: u8::from(system.is_emitting()),
            alive: u8::from(system.is_alive()),
        };
        unsafe { *out = status };
        StatusCode::Ok
    })
}
