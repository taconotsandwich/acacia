//! Shared FFI implementation for the 2D and 3D particle system exports.

use acacia_core::{AssetRef, Entity};
use acacia_scripting_core::abi::{ArgError, In, Out, out_slice, required, slice, utf8, write_iter};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_component_or_report, write_component_or_report};
use acacia_scripting_core::{
    FfiBool, FfiColor, FfiEntity, FfiParticle, FfiParticleEmitParams, FfiParticleParameterValue, FfiParticleSystem,
    FfiParticleSystemStatus, StatusCode, report,
};
use acacia_vfx::unstable::component_kit::{ParticleSystemAuthored, ParticleSystemComponent, ParticleVec, system};
use acacia_vfx::{
    EmitParams, EmitterState, FinishedAction, ParameterValue, Particle, ParticleEffect, SeedMode, StopBehavior,
};
use glam::{Vec2, Vec3, Vec4};

const CPU: u8 = 1;
const GPU: u8 = 2;

const KIND_FLOAT: u8 = 0;
const KIND_INT: u8 = 1;
const KIND_BOOL: u8 = 2;
const KIND_VEC2: u8 = 3;
const KIND_VEC3: u8 = 4;
const KIND_COLOR: u8 = 5;

const EMIT_POSITION: u32 = 1;
const EMIT_VELOCITY: u32 = 2;
const EMIT_LIFETIME: u32 = 4;
const EMIT_SIZE: u32 = 8;
const EMIT_ROTATION: u32 = 16;
const EMIT_ANGULAR_VELOCITY: u32 = 32;
const EMIT_COLOR: u32 = 64;
const EMIT_APPLY_SHAPE: u32 = 128;
const EMIT_KNOWN: u32 = 255;

/// Dimension-specific missing-component and invalid-backend messages.
#[derive(Debug, Clone, Copy)]
pub struct ParticleSystemMeta {
    pub cpu_missing: &'static str,
    pub gpu_missing: &'static str,
    pub unknown_backend: &'static str,
}

macro_rules! dispatch_system {
    ($meta:expr, $access:ident, $cpu:ty, $gpu:ty, $entity:expr, $backend:expr, |$system:ident| $body:expr) => {{
        let entity = Entity::from($entity);
        let backend: u8 = $backend;
        match backend {
            CPU => $access::<$cpu, _>(entity, $meta.cpu_missing, |$system| $body).unwrap_or_else(|status| status),
            GPU => $access::<$gpu, _>(entity, $meta.gpu_missing, |$system| $body).unwrap_or_else(|status| status),
            _ => unknown_backend($meta),
        }
    }};
}

fn dispatch_cpu<R>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    access: fn(Entity, &str, R) -> Result<StatusCode, StatusCode>,
    on_cpu: R,
) -> StatusCode {
    match backend {
        CPU => access(Entity::from(entity), meta.cpu_missing, on_cpu).unwrap_or_else(|status| status),
        GPU => {
            set_last_error("a GPU particle system keeps its particles on the device");
            StatusCode::InvalidArgument
        }
        _ => unknown_backend(meta),
    }
}

fn unknown_backend(meta: &ParticleSystemMeta) -> StatusCode {
    set_last_error(meta.unknown_backend);
    StatusCode::InvalidArgument
}

fn invalid(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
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

fn decode_authored(data: &FfiParticleSystem) -> Result<ParticleSystemAuthored, StatusCode> {
    let seed_mode = match data.seed_mode {
        0 => SeedMode::Fixed,
        1 => SeedMode::Random,
        _ => return Err(invalid("seed_mode must be 0 (Fixed) or 1 (Random)")),
    };
    let finished_action = match data.finished_action {
        0 => FinishedAction::None,
        1 => FinishedAction::Disable,
        2 => FinishedAction::Destroy,
        _ => return Err(invalid("finished_action must be 0 (None), 1 (Disable) or 2 (Destroy)")),
    };
    let auto_play = match data.auto_play {
        0 => false,
        1 => true,
        _ => return Err(invalid("auto_play must be 0 or 1")),
    };
    if !data.simulation_speed.is_finite() || data.simulation_speed < 0.0 {
        return Err(invalid("simulation_speed must be finite and not negative"));
    }
    Ok(ParticleSystemAuthored {
        effect: AssetRef::<ParticleEffect>::from_bytes(data.effect),
        seed: data.seed,
        max_particles: data.max_particles,
        sorting_order: data.sorting_order,
        simulation_speed: data.simulation_speed,
        seed_mode,
        auto_play,
        finished_action,
    })
}

fn encode_authored(fields: ParticleSystemAuthored) -> FfiParticleSystem {
    FfiParticleSystem {
        effect: fields.effect.to_bytes(),
        seed: fields.seed,
        max_particles: fields.max_particles,
        sorting_order: fields.sorting_order,
        simulation_speed: fields.simulation_speed,
        seed_mode: seed_mode_code(fields.seed_mode),
        auto_play: u8::from(fields.auto_play),
        finished_action: finished_action_code(fields.finished_action),
    }
}

pub fn particle_system_get<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    out: Out<'_, FfiParticleSystem>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    dispatch_system!(meta, read_component_or_report, Cpu, Gpu, entity, backend, |system| {
        out.write(encode_authored(system.authored_fields()));
        StatusCode::Ok
    })
}

pub fn particle_system_set<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    data: In<'_, FfiParticleSystem>,
) -> StatusCode {
    let data = match required(data) {
        Ok(data) => data,
        Err(err) => return report("data", err),
    };
    let authored = match decode_authored(data) {
        Ok(authored) => authored,
        Err(status) => return status,
    };
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        system.apply_authored_fields(authored);
        StatusCode::Ok
    })
}

pub fn particle_system_get_status<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    out: Out<'_, FfiParticleSystemStatus>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    dispatch_system!(meta, read_component_or_report, Cpu, Gpu, entity, backend, |system| {
        out.write(FfiParticleSystemStatus {
            particle_count: system::particle_count(system),
            pending_emit: system::pending_emit(system),
            playback_time: system::playback_time(system),
            state: state_code(system::state(system)),
            emitting: u8::from(system::is_emitting(system)),
            alive: u8::from(system::state(system) != EmitterState::Stopped),
        });
        StatusCode::Ok
    })
}

fn decode_parameter(value: &FfiParticleParameterValue) -> Result<ParameterValue, StatusCode> {
    if ![value.x, value.y, value.z, value.w]
        .iter()
        .all(|component| component.is_finite())
    {
        return Err(invalid("parameter values must be finite"));
    }
    match value.kind {
        KIND_FLOAT => Ok(ParameterValue::Float(value.x)),
        KIND_INT => Ok(ParameterValue::Int(value.int_value)),
        KIND_BOOL => Ok(ParameterValue::Bool(value.x != 0.0)),
        KIND_VEC2 => Ok(ParameterValue::Vec2(Vec2::new(value.x, value.y))),
        KIND_VEC3 => Ok(ParameterValue::Vec3(Vec3::new(value.x, value.y, value.z))),
        KIND_COLOR => Ok(ParameterValue::Color(Vec4::new(value.x, value.y, value.z, value.w))),
        _ => Err(invalid("value.kind must be 0 to 5")),
    }
}

fn encode_parameter(value: ParameterValue) -> Option<FfiParticleParameterValue> {
    let mut out = FfiParticleParameterValue {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 0.0,
        int_value: 0,
        kind: KIND_FLOAT,
    };
    match value {
        ParameterValue::Float(x) => out.x = x,
        ParameterValue::Int(i) => {
            out.kind = KIND_INT;
            out.int_value = i;
            out.x = i as f32;
        }
        ParameterValue::Bool(b) => {
            out.kind = KIND_BOOL;
            out.x = if b { 1.0 } else { 0.0 };
        }
        ParameterValue::Vec2(v) => {
            out.kind = KIND_VEC2;
            [out.x, out.y] = v.to_array();
        }
        ParameterValue::Vec3(v) => {
            out.kind = KIND_VEC3;
            [out.x, out.y, out.z] = v.to_array();
        }
        ParameterValue::Color(v) => {
            out.kind = KIND_COLOR;
            [out.x, out.y, out.z, out.w] = v.to_array();
        }
        _ => return None,
    }
    Some(out)
}

/// # Safety
///
/// `name` points to `len` readable bytes, or `len` is 0.
pub unsafe fn particle_system_set_parameter<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    name: *const u8,
    len: i32,
    value: In<'_, FfiParticleParameterValue>,
) -> StatusCode {
    let value = match required(value) {
        Ok(value) => value,
        Err(err) => return report("value", err),
    };
    // SAFETY: caller guarantees `name` holds `len` readable UTF-8 bytes.
    let name = match unsafe { utf8(name, len) } {
        Ok(name) => name,
        Err(err) => return report("name", err),
    };
    let value = match decode_parameter(value) {
        Ok(value) => value,
        Err(status) => return status,
    };
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        system::set_parameter(system, name, value);
        StatusCode::Ok
    })
}

/// # Safety
///
/// `name` points to `len` readable bytes, or `len` is 0.
pub unsafe fn particle_system_get_parameter<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    name: *const u8,
    len: i32,
    out: Out<'_, FfiParticleParameterValue>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    // SAFETY: caller guarantees `name` holds `len` readable UTF-8 bytes.
    let name = match unsafe { utf8(name, len) } {
        Ok(name) => name,
        Err(err) => return report("name", err),
    };
    dispatch_system!(meta, read_component_or_report, Cpu, Gpu, entity, backend, |system| {
        match system::parameter(system, name) {
            Some(value) => match encode_parameter(value) {
                Some(value) => {
                    out.write(value);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("the parameter's value kind has no FFI code");
                    StatusCode::Unsupported
                }
            },
            None => invalid("the effect declares no such parameter (or has not loaded)"),
        }
    })
}

/// # Safety
///
/// `name` points to `len` readable bytes, or `len` is 0.
pub unsafe fn particle_system_has_parameter<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    name: *const u8,
    len: i32,
    out_has: Out<'_, FfiBool>,
) -> StatusCode {
    if out_has.is_null() {
        return report("out_has", ArgError::Null { len: None });
    }
    // SAFETY: caller guarantees `name` holds `len` readable UTF-8 bytes.
    let name = match unsafe { utf8(name, len) } {
        Ok(name) => name,
        Err(err) => return report("name", err),
    };
    dispatch_system!(meta, read_component_or_report, Cpu, Gpu, entity, backend, |system| {
        out_has.write(FfiBool::from(system::has_parameter(system, name)));
        StatusCode::Ok
    })
}

/// # Safety
///
/// `name` points to `len` readable bytes, or `len` is 0.
pub unsafe fn particle_system_reset_parameter<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    name: *const u8,
    len: i32,
    out_removed: Out<'_, FfiBool>,
) -> StatusCode {
    if out_removed.is_null() {
        return report("out_removed", ArgError::Null { len: None });
    }
    // SAFETY: caller guarantees `name` holds `len` readable UTF-8 bytes.
    let name = match unsafe { utf8(name, len) } {
        Ok(name) => name,
        Err(err) => return report("name", err),
    };
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        out_removed.write(FfiBool::from(system::reset_parameter(system, name)));
        StatusCode::Ok
    })
}

fn encode_particle<V: ParticleVec>(particle: &Particle<V>) -> FfiParticle {
    let color = particle.color;
    FfiParticle {
        position: particle.position.to_vec3(),
        velocity: particle.velocity.to_vec3(),
        color: FfiColor {
            r: color.x,
            g: color.y,
            b: color.z,
            a: color.w,
        },
        age: particle.age,
        lifetime: particle.lifetime,
        size: particle.size,
        rotation: particle.rotation,
        angular_velocity: particle.angular_velocity,
    }
}

fn decode_particle<V: ParticleVec>(particle: &FfiParticle) -> Particle<V> {
    let mut out = Particle::new(
        V::from_vec3(particle.position),
        V::from_vec3(particle.velocity),
        particle.lifetime,
    );
    let color = particle.color;
    out.color = Vec4::new(color.r, color.g, color.b, color.a);
    out.age = particle.age;
    out.size = particle.size;
    out.rotation = particle.rotation;
    out.angular_velocity = particle.angular_velocity;
    out
}

/// # Safety
///
/// `out_particles` points to `capacity` writable records, or `capacity` is 0.
pub unsafe fn particle_system_get_particles<Cpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    out_particles: *mut FfiParticle,
    capacity: i32,
    out_count: Out<'_, i32>,
) -> StatusCode {
    if out_count.is_null() {
        return report("out_count", ArgError::Null { len: None });
    }
    // SAFETY: caller guarantees `out_particles` holds `capacity` writable records.
    let out_particles = match unsafe { out_slice(out_particles, capacity) } {
        Ok(out) => out,
        Err(err) => return report("out_particles", err),
    };
    dispatch_cpu(meta, entity, backend, read_component_or_report, |system: &Cpu| {
        let live = system::live_particles(system);
        let count = live.len();
        let _ = write_iter(out_particles, live.map(|particle| encode_particle(&particle)));
        out_count.write(i32::try_from(count).unwrap_or(i32::MAX));
        StatusCode::Ok
    })
}

/// # Safety
///
/// `particles` points to `count` readable records, or `count` is 0.
pub unsafe fn particle_system_set_particles<Cpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    particles: *const FfiParticle,
    count: i32,
    out_written: Out<'_, i32>,
) -> StatusCode {
    // SAFETY: caller guarantees `particles` holds `count` readable records.
    let written = match unsafe { slice(particles, count) } {
        Ok(written) => written,
        Err(err) => return report("particles", err),
    };
    dispatch_cpu(meta, entity, backend, write_component_or_report, |system: &mut Cpu| {
        let written = system::write_particles_from(system, written.iter().map(decode_particle::<Cpu::Vec>));
        out_written.write(i32::try_from(written).unwrap_or(i32::MAX));
        StatusCode::Ok
    })
}

pub fn particle_system_play<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
) -> StatusCode {
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        system::play(system);
        StatusCode::Ok
    })
}

pub fn particle_system_pause<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
) -> StatusCode {
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        system::pause(system);
        StatusCode::Ok
    })
}

pub fn particle_system_stop<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    behavior: u8,
) -> StatusCode {
    let behavior = match behavior {
        0 => StopBehavior::StopEmitting,
        1 => StopBehavior::StopEmittingAndClear,
        _ => return invalid("behavior must be 0 (StopEmitting) or 1 (StopEmittingAndClear)"),
    };
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        system::stop_with(system, behavior);
        StatusCode::Ok
    })
}

pub fn particle_system_restart<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    keep_seed: FfiBool,
) -> StatusCode {
    let keep_seed = bool::from(keep_seed);
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        system::restart(system, keep_seed);
        StatusCode::Ok
    })
}

pub fn particle_system_clear<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
) -> StatusCode {
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        system::clear(system);
        StatusCode::Ok
    })
}

pub fn particle_system_simulate<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    seconds: f32,
    restart: FfiBool,
) -> StatusCode {
    if !seconds.is_finite() || seconds < 0.0 {
        return invalid("seconds must be finite and not negative");
    }
    let restart = bool::from(restart);
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        system::simulate(system, seconds, restart);
        StatusCode::Ok
    })
}

pub fn particle_system_emit<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    count: u32,
) -> StatusCode {
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        system::emit(system, count);
        StatusCode::Ok
    })
}

fn decode_emit_params<V: ParticleVec>(params: &FfiParticleEmitParams) -> EmitParams<V> {
    let set = |bit: u32| params.flags & bit != 0;
    let mut emit = EmitParams::new();
    emit.position = set(EMIT_POSITION).then(|| V::from_vec3(params.position));
    emit.velocity = set(EMIT_VELOCITY).then(|| V::from_vec3(params.velocity));
    emit.lifetime = set(EMIT_LIFETIME).then_some(params.lifetime);
    emit.size = set(EMIT_SIZE).then_some(params.size);
    emit.rotation = set(EMIT_ROTATION).then_some(params.rotation);
    emit.angular_velocity = set(EMIT_ANGULAR_VELOCITY).then_some(params.angular_velocity);
    emit.color = set(EMIT_COLOR).then(|| {
        let color = params.color;
        Vec4::new(color.r, color.g, color.b, color.a)
    });
    emit.apply_shape_to_position = set(EMIT_APPLY_SHAPE);
    emit
}

pub fn particle_system_emit_with<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    count: u32,
    params: In<'_, FfiParticleEmitParams>,
) -> StatusCode {
    let params = match required(params) {
        Ok(params) => *params,
        Err(err) => return report("params", err),
    };
    if params.flags & !EMIT_KNOWN != 0 {
        return invalid("params.flags has unknown bits");
    }
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        system::emit_with(system, count, decode_emit_params(&params));
        StatusCode::Ok
    })
}
