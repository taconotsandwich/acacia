//! Per-frame readers for the particle events (`acacia_particle_*_events_read`).
//!
//! Each reader copies the current frame's events of one kind out of the ECS
//! event front buffer. A per-kind cursor makes repeated calls in the same
//! frame continue where the last stopped (chunked reads), and resets when
//! the frame advances.

use acacia_core::Resource;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::time::TimeResource;
use acacia_scripting_core::{
    FfiEntity, FfiParticleCollisionEvent, FfiParticleDeathEvent, FfiParticleSystemFinishedEvent,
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

/// Copy this frame's unread `E` events into `out` (at most `capacity`),
/// advancing the kind's cursor. A null buffer with zero capacity returns the
/// unread count without advancing; invalid arguments return `-1`.
///
/// # Safety
///
/// `out` must point to `capacity` writable records when `capacity > 0`.
unsafe fn drain<E: acacia_ecs::Event, F>(
    out: *mut F,
    capacity: i32,
    cursor: fn(&mut ParticleEventDrainState) -> &mut Cursor,
    convert: fn(&E) -> F,
) -> i32 {
    if capacity < 0 || (out.is_null() && capacity > 0) {
        return -1;
    }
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
        if out.is_null() || capacity == 0 {
            return remaining as i32;
        }
        let count = remaining.min(capacity as usize);
        if let Some(events) = world.read_events::<E>() {
            for (offset, event) in events[start..start + count].iter().enumerate() {
                unsafe { *out.add(offset) = convert(event) };
            }
        }
        cursor(world.resource_mut::<ParticleEventDrainState>()).next = start + count;
        count as i32
    })
    .unwrap_or(0)
}

/// Copy this frame's unread particle death events.
///
/// # Safety
///
/// `out_events` must point to `out_capacity` writable records when the
/// capacity is greater than zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_death_events_read(
    out_events: *mut FfiParticleDeathEvent,
    out_capacity: i32,
) -> i32 {
    unsafe { drain(out_events, out_capacity, |state| &mut state.death, death) }
}

/// Copy this frame's unread particle collision events.
///
/// # Safety
///
/// `out_events` must point to `out_capacity` writable records when the
/// capacity is greater than zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_collision_events_read(
    out_events: *mut FfiParticleCollisionEvent,
    out_capacity: i32,
) -> i32 {
    unsafe {
        drain(
            out_events,
            out_capacity,
            |state| &mut state.collision,
            collision,
        )
    }
}

/// Copy this frame's unread particle-system finished events.
///
/// # Safety
///
/// `out_events` must point to `out_capacity` writable records when the
/// capacity is greater than zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_finished_events_read(
    out_events: *mut FfiParticleSystemFinishedEvent,
    out_capacity: i32,
) -> i32 {
    unsafe {
        drain(
            out_events,
            out_capacity,
            |state| &mut state.finished,
            finished,
        )
    }
}

#[cfg(test)]
#[path = "../tests/ffi/particle_events/mod.rs"]
mod tests;
