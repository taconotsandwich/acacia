//! Per-frame readers for the particle events (`acacia_particle_*_events_read`).
//!
//! Each reader copies the current frame's events of one kind out of the ECS
//! event front buffer. A per-kind cursor makes repeated calls in the same
//! frame continue where the last stopped (chunked reads), and resets when
//! the frame advances.

use std::mem::MaybeUninit;

use acacia_core::Resource;
use acacia_scripting_core::abi::out_slice;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::time::TimeResource;
use acacia_scripting_core::{
    FfiEntity, FfiParticleCollisionEvent, FfiParticleDeathEvent, FfiParticleSystemFinishedEvent,
    report,
};
use acacia_vfx::{
    ParticleCollisionEvent, ParticleDeathEvent, ParticleDimension, ParticleSystemFinishedEvent,
};

/// One event kind's read position in the current frame.
#[derive(Default, Clone, Copy)]
struct Cursor {
    frame: Option<u64>,
    next: usize,
}

#[derive(Default)]
struct ParticleEventDrainState {
    death: Cursor,
    collision: Cursor,
    finished: Cursor,
}

impl Resource for ParticleEventDrainState {}

/// The FFI dimension code (`1` 2D, `2` 3D).
fn dimension_code(dimension: ParticleDimension) -> u8 {
    match dimension {
        ParticleDimension::D2 => 1,
        _ => 2,
    }
}

fn death(event: &ParticleDeathEvent) -> FfiParticleDeathEvent {
    FfiParticleDeathEvent {
        emitter: FfiEntity::from(event.emitter),
        position: event.position,
        velocity: event.velocity,
        lifetime: event.lifetime,
        dimension: dimension_code(event.dimension),
    }
}

fn collision(event: &ParticleCollisionEvent) -> FfiParticleCollisionEvent {
    FfiParticleCollisionEvent {
        emitter: FfiEntity::from(event.emitter),
        collided_entity: event.collided.map(FfiEntity::from).unwrap_or(FfiEntity(0)),
        position: event.position,
        normal: event.normal,
        dimension: dimension_code(event.dimension),
    }
}

fn finished(event: &ParticleSystemFinishedEvent) -> FfiParticleSystemFinishedEvent {
    FfiParticleSystemFinishedEvent {
        emitter: FfiEntity::from(event.emitter),
        dimension: dimension_code(event.dimension),
    }
}

/// Copy this frame's unread `E` events into the front of `out`, advancing the
/// kind's cursor. An empty `out` returns the unread count without advancing.
fn drain<E: acacia_ecs::Event, F>(
    out: &mut [MaybeUninit<F>],
    cursor: fn(&mut ParticleEventDrainState) -> &mut Cursor,
    convert: fn(&E) -> F,
) -> i32 {
    with_world_mut(|world| {
        if world.get_resource::<ParticleEventDrainState>().is_none() {
            world.insert_resource(ParticleEventDrainState::default());
        }
        let frame = world
            .get_resource::<TimeResource>()
            .map_or(0, |time| time.frame_count);
        let total = world.read_events::<E>().map_or(0, |events| events.len());
        let start = {
            let cursor = cursor(world.resource_mut::<ParticleEventDrainState>());
            if cursor.frame != Some(frame) {
                *cursor = Cursor {
                    frame: Some(frame),
                    next: 0,
                };
            }
            cursor.next.min(total)
        };
        let remaining = total - start;
        if out.is_empty() {
            return remaining as i32;
        }
        let count = remaining.min(out.len());
        if let Some(events) = world.read_events::<E>() {
            for (slot, event) in out.iter_mut().zip(&events[start..start + count]) {
                slot.write(convert(event));
            }
        }
        cursor(world.resource_mut::<ParticleEventDrainState>()).next = start + count;
        count as i32
    })
    .unwrap_or(0)
}

/// Copy this frame's unread particle death events.
///
/// Returns the number copied. A zero capacity counts the unread events without
/// consuming them; a bad buffer argument answers `-1`.
///
/// # Safety
///
/// `out_events` points to `out_capacity` writable records, or `out_capacity`
/// is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_death_events_read(
    out_events: *mut FfiParticleDeathEvent,
    out_capacity: i32,
) -> i32 {
    // SAFETY: C# passes `out_events` as `out_capacity` writable records.
    match unsafe { out_slice(out_events, out_capacity) } {
        Ok(out) => drain(out, |state| &mut state.death, death),
        Err(err) => {
            report("out_events", err);
            -1
        }
    }
}

/// Copy this frame's unread particle collision events.
///
/// Returns the number copied. A zero capacity counts the unread events without
/// consuming them; a bad buffer argument answers `-1`.
///
/// # Safety
///
/// `out_events` points to `out_capacity` writable records, or `out_capacity`
/// is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_collision_events_read(
    out_events: *mut FfiParticleCollisionEvent,
    out_capacity: i32,
) -> i32 {
    // SAFETY: C# passes `out_events` as `out_capacity` writable records.
    match unsafe { out_slice(out_events, out_capacity) } {
        Ok(out) => drain(out, |state| &mut state.collision, collision),
        Err(err) => {
            report("out_events", err);
            -1
        }
    }
}

/// Copy this frame's unread particle-system finished events.
///
/// Returns the number copied. A zero capacity counts the unread events without
/// consuming them; a bad buffer argument answers `-1`.
///
/// # Safety
///
/// `out_events` points to `out_capacity` writable records, or `out_capacity`
/// is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_finished_events_read(
    out_events: *mut FfiParticleSystemFinishedEvent,
    out_capacity: i32,
) -> i32 {
    // SAFETY: C# passes `out_events` as `out_capacity` writable records.
    match unsafe { out_slice(out_events, out_capacity) } {
        Ok(out) => drain(out, |state| &mut state.finished, finished),
        Err(err) => {
            report("out_events", err);
            -1
        }
    }
}

#[cfg(test)]
#[path = "../tests/ffi/particle_events/mod.rs"]
mod tests;
