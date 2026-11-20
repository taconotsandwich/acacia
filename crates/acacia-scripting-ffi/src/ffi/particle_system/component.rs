use acacia_core::AssetRef;
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{
    FfiEntity, FfiParticleSystem, FfiParticleSystemStatus, StatusCode, report,
};
use acacia_vfx::{EmitterState, FinishedAction, SeedMode};

use super::access::with_particle_system;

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
                ));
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
            seed_mode,
            auto_play,
            finished_action,
        })
    }
}

/// Copy the authored fields of a particle system (any of the four).
macro_rules! encode_system {
    ($system:expr) => {
        FfiParticleSystem {
            effect: $system.effect.to_bytes(),
            seed: $system.seed,
            max_particles: $system.max_particles,
            sorting_order: $system.sorting_order,
            simulation_speed: $system.simulation_speed,
            seed_mode: seed_mode_code($system.seed_mode),
            auto_play: u8::from($system.auto_play),
            finished_action: finished_action_code($system.finished_action),
        }
    };
}

/// Read a particle system's authored fields.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system_get(
    entity: FfiEntity,
    system_kind: u8,
    out: Out<'_, FfiParticleSystem>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    with_particle_system!(read_component_or_report, entity, system_kind, |system| {
        out.write(encode_system!(system));
        StatusCode::Ok
    })
}

/// Update a particle system's authored fields in place, keeping its live
/// particles and playback. Never inserts the component: a missing system is
/// reported.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system_set(
    entity: FfiEntity,
    system_kind: u8,
    data: In<'_, FfiParticleSystem>,
) -> StatusCode {
    let data = match required(data) {
        Ok(data) => data,
        Err(err) => return report("data", err),
    };
    let authored = match Authored::decode(data) {
        Ok(authored) => authored,
        Err(status) => return status,
    };
    with_particle_system!(write_component_or_report, entity, system_kind, |system| {
        system.effect = authored.effect;
        system.seed = authored.seed;
        system.max_particles = authored.max_particles;
        system.sorting_order = authored.sorting_order;
        system.simulation_speed = authored.simulation_speed;
        system.seed_mode = authored.seed_mode;
        system.auto_play = authored.auto_play;
        system.finished_action = authored.finished_action;
        StatusCode::Ok
    })
}

/// Read a particle system's state, live particle count and playback time.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system_get_status(
    entity: FfiEntity,
    system_kind: u8,
    out: Out<'_, FfiParticleSystemStatus>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    with_particle_system!(read_component_or_report, entity, system_kind, |system| {
        let status = FfiParticleSystemStatus {
            particle_count: system.particle_count(),
            pending_emit: system.pending_emit(),
            playback_time: system.playback_time(),
            state: state_code(system.state()),
            emitting: u8::from(system.is_emitting()),
            alive: u8::from(system.is_alive()),
        };
        out.write(status);
        StatusCode::Ok
    })
}
