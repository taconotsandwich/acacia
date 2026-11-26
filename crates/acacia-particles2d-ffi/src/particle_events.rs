//! Per-frame readers for the 2D particle events
//! (`acacia_particle_*2d_events_read`).
//!
//! Each reader copies the current frame's events of one kind that a 2D
//! system emitted out of the ECS event front buffer. A per-kind cursor makes
//! repeated calls in the same frame continue where the last stopped (chunked
//! reads), and resets when the frame advances.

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

/// The FFI dimension code of a 2D system's events.
const DIMENSION: u8 = 1;

fn death(event: &ParticleDeathEvent) -> Option<FfiParticleDeathEvent> {
    (event.dimension == ParticleDimension::D2).then(|| FfiParticleDeathEvent {
        emitter: FfiEntity::from(event.emitter),
        position: event.position,
        velocity: event.velocity,
        lifetime: event.lifetime,
        dimension: DIMENSION,
    })
}

fn collision(event: &ParticleCollisionEvent) -> Option<FfiParticleCollisionEvent> {
    (event.dimension == ParticleDimension::D2).then(|| FfiParticleCollisionEvent {
        emitter: FfiEntity::from(event.emitter),
        collided_entity: event.collided.map(FfiEntity::from).unwrap_or(FfiEntity(0)),
        position: event.position,
        normal: event.normal,
        dimension: DIMENSION,
    })
}

fn finished(event: &ParticleSystemFinishedEvent) -> Option<FfiParticleSystemFinishedEvent> {
    (event.dimension == ParticleDimension::D2).then(|| FfiParticleSystemFinishedEvent {
        emitter: FfiEntity::from(event.emitter),
        dimension: DIMENSION,
    })
}

/// Copy this frame's unread 2D `E` events into the front of `out`, advancing
/// the kind's cursor. An empty `out` returns the unread count without
/// advancing.
fn drain<E: acacia_ecs::Event, F>(
    out: &mut [MaybeUninit<F>],
    cursor: fn(&mut ParticleEventDrainState) -> &mut Cursor,
    convert: fn(&E) -> Option<F>,
) -> i32 {
    with_world_mut(|world| {
        if world.get_resource::<ParticleEventDrainState>().is_none() {
            world.insert_resource(ParticleEventDrainState::default());
        }
        let frame = world
            .get_resource::<TimeResource>()
            .map_or(0, |time| time.frame_count);
        let total = world
            .read_events::<E>()
            .map_or(0, |events| events.iter().filter_map(convert).count());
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
            let unread = events.iter().filter_map(convert).skip(start);
            for (slot, event) in out.iter_mut().zip(unread) {
                slot.write(event);
            }
        }
        cursor(world.resource_mut::<ParticleEventDrainState>()).next = start + count;
        count as i32
    })
    .unwrap_or(0)
}

/// Copy this frame's unread 2D particle death events.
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
pub unsafe extern "C" fn acacia_particle_death2d_events_read(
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
/// Copy this frame's unread 2D particle collision events.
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
pub unsafe extern "C" fn acacia_particle_collision2d_events_read(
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

/// Copy this frame's unread 2D particle-system finished events.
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
pub unsafe extern "C" fn acacia_particle_finished2d_events_read(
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
