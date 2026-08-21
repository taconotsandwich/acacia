use acacia_core::Resource;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::time::TimeResource;
use acacia_scripting_core::{FfiEntity, FfiVec3};
use acacia_vfx::{ParticleCollisionEvent, ParticleDeathEvent};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiParticleDeathEvent {
    pub position: FfiVec3,
    pub velocity: FfiVec3,
    pub lifetime: f32,
}

impl Default for FfiParticleDeathEvent {
    fn default() -> Self {
        Self {
            position: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            velocity: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            lifetime: 0.0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiParticleCollisionEvent {
    pub position: FfiVec3,
    pub normal: FfiVec3,
    pub collided_entity: FfiEntity,
}

impl Default for FfiParticleCollisionEvent {
    fn default() -> Self {
        Self {
            position: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            normal: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            collided_entity: FfiEntity(0),
        }
    }
}

#[derive(Default)]
struct ParticleEventDrainState {
    death_frame: Option<u64>,
    death_next_index: usize,
    collision_frame: Option<u64>,
    collision_next_index: usize,
}

impl Resource for ParticleEventDrainState {}

fn current_frame(world: &acacia_ecs::World) -> u64 {
    world
        .get_resource::<TimeResource>()
        .map(|time| time.frame_count)
        .unwrap_or(0)
}

impl From<ParticleDeathEvent> for FfiParticleDeathEvent {
    fn from(event: ParticleDeathEvent) -> Self {
        Self {
            position: FfiVec3 {
                x: event.position.x,
                y: event.position.y,
                z: event.position.z,
            },
            velocity: FfiVec3 {
                x: event.velocity.x,
                y: event.velocity.y,
                z: event.velocity.z,
            },
            lifetime: event.lifetime,
        }
    }
}

impl From<ParticleCollisionEvent> for FfiParticleCollisionEvent {
    fn from(event: ParticleCollisionEvent) -> Self {
        Self {
            position: FfiVec3 {
                x: event.position.x,
                y: event.position.y,
                z: event.position.z,
            },
            normal: FfiVec3 {
                x: event.normal.x,
                y: event.normal.y,
                z: event.normal.z,
            },
            collided_entity: event.collided.map(FfiEntity::from).unwrap_or(FfiEntity(0)),
        }
    }
}

/// Drain VFX death events from the current ECS event front-buffer into C#.
///
/// Returns the number of events copied. A null output pointer with zero capacity
/// probes the remaining count without advancing the per-frame cursor.
///
/// # Safety
///
/// `out_events` must point to `out_capacity` writable records when capacity is
/// greater than zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_particle_death_events_read(
    out_events: *mut FfiParticleDeathEvent,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 || (out_events.is_null() && out_capacity > 0) {
        return -1;
    }

    with_world_mut(|world| {
        if world.get_resource::<ParticleEventDrainState>().is_none() {
            world.insert_resource(ParticleEventDrainState::default());
        }

        let frame = current_frame(world);
        let total = world
            .read_events::<ParticleDeathEvent>()
            .map(|events| events.len())
            .unwrap_or(0);

        let start = {
            let state = world.resource_mut::<ParticleEventDrainState>();
            if state.death_frame != Some(frame) {
                state.death_frame = Some(frame);
                state.death_next_index = 0;
            }
            state.death_next_index.min(total)
        };

        let remaining = total.saturating_sub(start);
        if out_events.is_null() || out_capacity == 0 {
            return remaining as i32;
        }

        let count = remaining.min(out_capacity as usize);
        if count == 0 {
            return 0;
        }

        if let Some(events) = world.read_events::<ParticleDeathEvent>() {
            for (offset, event) in events[start..start + count].iter().enumerate() {
                unsafe {
                    *out_events.add(offset) = (*event).into();
                }
            }
        }

        let state = world.resource_mut::<ParticleEventDrainState>();
        state.death_next_index = start + count;
        count as i32
    })
    .unwrap_or(0)
}

/// Drain VFX collision events from the current ECS event front-buffer into C#.
///
/// Returns the number of events copied. A null output pointer with zero capacity
/// probes the remaining count without advancing the per-frame cursor.
///
/// # Safety
///
/// `out_events` must point to `out_capacity` writable records when capacity is
/// greater than zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_particle_collision_events_read(
    out_events: *mut FfiParticleCollisionEvent,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 || (out_events.is_null() && out_capacity > 0) {
        return -1;
    }

    with_world_mut(|world| {
        if world.get_resource::<ParticleEventDrainState>().is_none() {
            world.insert_resource(ParticleEventDrainState::default());
        }

        let frame = current_frame(world);
        let total = world
            .read_events::<ParticleCollisionEvent>()
            .map(|events| events.len())
            .unwrap_or(0);

        let start = {
            let state = world.resource_mut::<ParticleEventDrainState>();
            if state.collision_frame != Some(frame) {
                state.collision_frame = Some(frame);
                state.collision_next_index = 0;
            }
            state.collision_next_index.min(total)
        };

        let remaining = total.saturating_sub(start);
        if out_events.is_null() || out_capacity == 0 {
            return remaining as i32;
        }

        let count = remaining.min(out_capacity as usize);
        if count == 0 {
            return 0;
        }

        if let Some(events) = world.read_events::<ParticleCollisionEvent>() {
            for (offset, event) in events[start..start + count].iter().enumerate() {
                unsafe {
                    *out_events.add(offset) = (*event).into();
                }
            }
        }

        let state = world.resource_mut::<ParticleEventDrainState>();
        state.collision_next_index = start + count;
        count as i32
    })
    .unwrap_or(0)
}

#[cfg(test)]
#[path = "../tests/ffi/particle_events/mod.rs"]
mod tests;
