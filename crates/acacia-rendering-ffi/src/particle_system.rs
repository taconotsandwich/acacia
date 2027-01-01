//! Shared FFI implementation for the 2D and 3D particle system exports.

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetRef, Entity, Quaternion, Vector2, Vector3, Vector4};
use acacia_ffi_abi::{ArgError, IdIn, In, Out, out_slice, required, slice, utf8, write_iter};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_component_or_report, with_world_status, write_component_or_report};
use acacia_scripting_core::ffi::clock::{parse_clock_id, write_clock_name};
use acacia_scripting_core::{
    FfiBool, FfiColor, FfiEntity, FfiParticle, FfiParticleEmitParams, FfiParticleParameterValue, FfiParticleSystem,
    FfiParticleSystemStatus, FfiQuat, FfiVec3, StatusCode, report,
};
use acacia_vfx::engine::component_kit::{
    ParticleSystemAuthored, ParticleSystemComponent, ParticleVec, resolve_world_effect, system,
};
use acacia_vfx::{
    ParameterValue, Particle, ParticleEmitParams, ParticleFinishedAction, ParticleSeedMode, ParticleStopBehavior,
    ParticleSystemError, ParticleSystemState,
};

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
const EMIT_CUSTOM_DATA: u32 = 256;
const EMIT_KNOWN: u32 = 511;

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

fn refused(error: ParticleSystemError) -> StatusCode {
    invalid(&error.to_string())
}

fn status_of(result: Result<(), ParticleSystemError>) -> StatusCode {
    result.map_or_else(refused, |()| StatusCode::Ok)
}

fn seed_mode_code(mode: ParticleSeedMode) -> u8 {
    match mode {
        ParticleSeedMode::Fixed => 0,
        _ => 1,
    }
}

fn finished_action_code(action: ParticleFinishedAction) -> u8 {
    match action {
        ParticleFinishedAction::None => 0,
        ParticleFinishedAction::Disable => 1,
        _ => 2,
    }
}

fn state_code(state: ParticleSystemState) -> u8 {
    match state {
        ParticleSystemState::Playing => 0,
        ParticleSystemState::Paused => 1,
        ParticleSystemState::Stopped => 2,
        _ => 3,
    }
}

fn decode_authored(data: &FfiParticleSystem) -> Result<ParticleSystemAuthored, StatusCode> {
    let seed_mode = match data.seed_mode {
        0 => ParticleSeedMode::Fixed,
        1 => ParticleSeedMode::Random,
        _ => return Err(invalid("seed_mode must be 0 (Fixed) or 1 (Random)")),
    };
    let finished_action = match data.finished_action {
        0 => ParticleFinishedAction::None,
        1 => ParticleFinishedAction::Disable,
        2 => ParticleFinishedAction::Destroy,
        _ => return Err(invalid("finished_action must be 0 (None), 1 (Disable) or 2 (Destroy)")),
    };
    let auto_play = match data.auto_play {
        0 => false,
        1 => true,
        _ => return Err(invalid("auto_play must be 0 or 1")),
    };
    system::check_simulation_speed(data.simulation_speed).map_err(refused)?;
    Ok(ParticleSystemAuthored {
        effect: AssetRef::new(acacia_core::engine::asset_id_from_bytes(data.effect)),
        seed: data.seed,
        max_particles: data.max_particles,
        sort_layer: SortLayer::new(data.sort_layer),
        sort_order: SortOrder::new(data.sort_order),
        simulation_speed: data.simulation_speed,
        seed_mode,
        auto_play,
        finished_action,
    })
}

fn encode_authored(fields: ParticleSystemAuthored) -> FfiParticleSystem {
    FfiParticleSystem {
        effect: *acacia_core::engine::asset_id_as_bytes(&fields.effect.id()),
        seed: fields.seed,
        max_particles: fields.max_particles,
        sort_order: fields.sort_order.value(),
        sort_layer: fields.sort_layer.index(),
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
            sub_emitter_particle_count: system::sub_emitter_particle_count(system),
            playback_time: system::playback_time(system),
            state: state_code(system::state(system)),
            emitting: u8::from(system::is_emitting(system)),
        });
        StatusCode::Ok
    })
}

/// # Safety
///
/// `out_ptr` points to `out_cap` writable bytes when the name is not empty.
pub unsafe fn particle_system_get_clock<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    if out_len.is_null() {
        return report("out_len", ArgError::Null { len: None });
    }
    dispatch_system!(meta, read_component_or_report, Cpu, Gpu, entity, backend, |system| {
        // SAFETY: the caller guarantees `out_ptr` holds `out_cap` writable bytes.
        unsafe { write_clock_name(Some(system.clock()), out_ptr, out_cap, out_len) }
    })
}

/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes.
pub unsafe fn particle_system_set_clock<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    // SAFETY: the caller guarantees `name_ptr` holds `name_len` readable bytes.
    let clock = match unsafe { parse_clock_id(name_ptr, name_len) } {
        Ok(clock) => clock,
        Err(status) => return status,
    };
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        system.set_clock(clock);
        StatusCode::Ok
    })
}

fn decode_parameter(value: &FfiParticleParameterValue) -> Result<ParameterValue, StatusCode> {
    let &FfiParticleParameterValue { x, y, z, w, .. } = value;
    let decoded = match value.kind {
        KIND_FLOAT => ParameterValue::Float(x),
        KIND_INT => ParameterValue::Int(value.int_value),
        KIND_BOOL => ParameterValue::Bool(x != 0.0),
        KIND_VEC2 => ParameterValue::Vector2(Vector2::new(x, y)),
        KIND_VEC3 => ParameterValue::Vector3(Vector3::new(x, y, z)),
        KIND_COLOR => ParameterValue::Color(Vector4::new(x, y, z, w)),
        _ => return Err(invalid("value.kind must be 0 to 5")),
    };
    if decoded.is_finite() {
        Ok(decoded)
    } else {
        Err(refused(ParticleSystemError::ParameterNotFinite))
    }
}

fn encode_parameter(value: ParameterValue) -> Option<FfiParticleParameterValue> {
    let (kind, int_value, [x, y, z, w]) = match value {
        ParameterValue::Float(x) => (KIND_FLOAT, 0, [x, 0.0, 0.0, 0.0]),
        ParameterValue::Int(int) => (KIND_INT, int, [int as f32, 0.0, 0.0, 0.0]),
        ParameterValue::Bool(on) => (KIND_BOOL, 0, [f32::from(u8::from(on)), 0.0, 0.0, 0.0]),
        ParameterValue::Vector2(v) => (KIND_VEC2, 0, [v.x, v.y, 0.0, 0.0]),
        ParameterValue::Vector3(v) => (KIND_VEC3, 0, [v.x, v.y, v.z, 0.0]),
        ParameterValue::Color(color) => (KIND_COLOR, 0, color.to_array()),
        _ => return None,
    };
    Some(FfiParticleParameterValue {
        x,
        y,
        z,
        w,
        int_value,
        kind,
    })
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
        out_has.write(FfiBool::from(system::parameter(system, name).is_some()));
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
        out_removed.write(FfiBool::from(system.parameter_overrides_mut().remove(name)));
        StatusCode::Ok
    })
}

pub fn particle_system_clear_parameters<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
) -> StatusCode {
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        system::parameters_mut(system).clear();
        StatusCode::Ok
    })
}

fn encode_particle<V: ParticleVec>(particle: &Particle<V, V::Rotation, V::Spin>) -> FfiParticle {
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
        rotation: V::rotation_lanes(particle.rotation),
        angular_velocity: Vector3::from_array(V::spin_lanes(particle.angular_velocity)),
        custom_data: particle.custom_data.to_array(),
        age: particle.age,
        lifetime: particle.lifetime,
        size: particle.size,
    }
}

fn decode_particle<V: ParticleVec>(particle: &FfiParticle) -> Particle<V, V::Rotation, V::Spin> {
    let mut out = Particle::new(
        V::from_vec3(particle.position),
        V::from_vec3(particle.velocity),
        particle.lifetime,
    );
    let color = particle.color;
    out.color = Vector4::new(color.r, color.g, color.b, color.a);
    out.age = particle.age;
    out.size = particle.size;
    out.rotation = V::rotation_from_lanes(particle.rotation);
    out.angular_velocity = V::spin_from_lanes(particle.angular_velocity.to_array());
    out.custom_data = Vector4::from_array(particle.custom_data);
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
        let live = system::particles(system);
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
        let written = match system::set_particles_from(system, written.iter().map(decode_particle::<Cpu::Vec>)) {
            Ok(written) => written,
            Err(error) => return refused(error),
        };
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
        0 => ParticleStopBehavior::StopEmitting,
        1 => ParticleStopBehavior::StopEmittingAndClear,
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
    let restart = bool::from(restart);
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        status_of(system::simulate(system, seconds, restart))
    })
}

/// The 3D `simulate_step` export: advance the system by `dt` seconds of
/// frame time with `effect`, the emitter at `position` and oriented by
/// `rotation`. The effect resolves through the world's asset server; one not
/// loaded yet is an invalid argument.
pub fn particle_system_simulate_step3d<Cpu, Gpu>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    effect: IdIn<'_>,
    dt: f32,
    position: FfiVec3,
    rotation: FfiQuat,
) -> StatusCode
where
    Cpu: ParticleSystemComponent<Vec = Vector3>,
    Gpu: ParticleSystemComponent<Vec = Vector3>,
{
    simulate_step::<Cpu, Gpu>(meta, entity, backend, effect, dt, position, Quaternion::from(rotation))
}

/// The 2D `simulate_step` export: advance the system by `dt` seconds of
/// frame time with `effect`, the emitter at `position` (its `x` and `y`) and
/// turned by `rotation` radians.
pub fn particle_system_simulate_step2d<Cpu, Gpu>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    effect: IdIn<'_>,
    dt: f32,
    position: FfiVec3,
    rotation: f32,
) -> StatusCode
where
    Cpu: ParticleSystemComponent<Vec = Vector2>,
    Gpu: ParticleSystemComponent<Vec = Vector2>,
{
    simulate_step::<Cpu, Gpu>(meta, entity, backend, effect, dt, position, rotation)
}

fn simulate_step<Cpu, Gpu>(
    meta: &ParticleSystemMeta,
    entity: FfiEntity,
    backend: u8,
    effect: IdIn<'_>,
    dt: f32,
    position: FfiVec3,
    rotation: <Cpu::Vec as ParticleVec>::Rotation,
) -> StatusCode
where
    Cpu: ParticleSystemComponent,
    Gpu: ParticleSystemComponent<Vec = Cpu::Vec>,
{
    let effect = match required(effect) {
        Ok(bytes) => AssetRef::new(acacia_core::engine::asset_id_from_bytes(*bytes)),
        Err(err) => return report("effect", err),
    };
    let position = <Cpu::Vec as ParticleVec>::from_vec3(Vector3::from(position));
    if let Err(error) = system::check_step(dt, position, rotation) {
        return refused(error);
    }
    let resolved = with_world_status(|world| {
        resolve_world_effect(world, effect).ok_or_else(|| invalid("effect is not a loaded particle effect"))
    });
    let effect = match resolved {
        Ok(effect) => effect,
        Err(status) => return status,
    };
    dispatch_system!(meta, write_component_or_report, Cpu, Gpu, entity, backend, |system| {
        status_of(system::simulate_step(system, &effect, dt, position, rotation))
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

fn decode_emit_params<V: ParticleVec>(params: &FfiParticleEmitParams) -> ParticleEmitParams<V, V::Rotation, V::Spin> {
    let set = |bit: u32| params.flags & bit != 0;
    let mut emit = ParticleEmitParams::new();
    emit.position = set(EMIT_POSITION).then(|| V::from_vec3(params.position));
    emit.velocity = set(EMIT_VELOCITY).then(|| V::from_vec3(params.velocity));
    emit.lifetime = set(EMIT_LIFETIME).then_some(params.lifetime);
    emit.size = set(EMIT_SIZE).then_some(params.size);
    emit.rotation = set(EMIT_ROTATION).then(|| V::rotation_from_lanes(params.rotation));
    emit.angular_velocity = set(EMIT_ANGULAR_VELOCITY).then(|| V::spin_from_lanes(params.angular_velocity.to_array()));
    emit.custom_data = set(EMIT_CUSTOM_DATA).then(|| Vector4::from_array(params.custom_data));
    emit.color = set(EMIT_COLOR).then(|| {
        let color = params.color;
        Vector4::new(color.r, color.g, color.b, color.a)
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
        status_of(system::emit_with(system, count, decode_emit_params(&params)))
    })
}

#[cfg(test)]
#[path = "tests/particle_system.rs"]
mod tests;
