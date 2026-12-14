use acacia_gpu::{GpuDevice, GpuError};

use crate::compiled::CompiledEffect;
use crate::gpu::program::{EVENT_BASE, EVENT_CAPACITY, EVENT_KINDS, EVENT_WORDS};
use crate::gpu::{BufferPool, ParticlePool, PoolLayout};

use super::compute::{EmitterFrame, clear_step, grant};
use super::slot::{GpuEmitterSlot, events_bytes, events_capacity, pool_layout, storage_cost};
use super::state::GpuParticleState;

// ---------------------------------------------------------------------------
// Live resizing: keep a slot, grow its pool in place, or rebuild it
// ---------------------------------------------------------------------------

/// What a slot holds, for deciding whether it still serves a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SlotShape {
    /// The emitter's own pool.
    pub(super) layout: PoolLayout,
    /// Trigger events each kind holds.
    pub(super) events_capacity: u32,
    /// The particle cap last asked for.
    pub(super) requested: u32,
}

/// What an emitter's slot does about this frame's request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SlotFit {
    /// The pool holds the request. Below the pool's capacity the spawn limit
    /// drains the particles down to it; none is killed.
    Keep,
    /// The request outgrew the pool: every particle moves into a larger one.
    Grow,
    /// The pool's shape changed, or it was cleared while larger than the
    /// request: start over with a fresh slot.
    Rebuild,
}

impl SlotShape {
    /// How a slot of this shape serves `requested` particles of `effect`.
    /// `cleared` when the emitter dropped its particles since the slot last
    /// ran, so nothing is lost by starting over.
    pub(super) fn fit(&self, effect: &CompiledEffect, requested: u32, cleared: bool) -> SlotFit {
        let capacity = self.layout.capacity;
        let same_shape =
            self.layout == pool_layout(effect, capacity) && self.events_capacity == events_capacity(capacity, effect);
        if !same_shape {
            return SlotFit::Rebuild;
        }
        if requested == capacity || requested == self.requested {
            // Exactly the pool, or a request the budget already cut down
            // (asking again would not change the grant).
            return SlotFit::Keep;
        }
        match (cleared, requested < capacity) {
            // Nothing alive to keep: a fresh pool of the requested size.
            (true, _) => SlotFit::Rebuild,
            (false, true) => SlotFit::Keep,
            (false, false) => SlotFit::Grow,
        }
    }
}

impl GpuEmitterSlot {
    pub(super) fn shape(&self) -> SlotShape {
        SlotShape {
            layout: self.main.layout(),
            events_capacity: self.events_capacity,
            requested: self.requested,
        }
    }
}

/// A slot's trigger events for `capacity` events per kind, the header naming
/// the capacity. `COPY_SRC` lets a grown slot carry its pending events over.
pub(super) fn events_buffer(gpu: &GpuDevice, capacity: u32) -> Result<acacia_gpu::api::Buffer, GpuError> {
    let mut header = vec![0u32; EVENT_BASE as usize];
    header[EVENT_CAPACITY as usize] = capacity;
    let events_desc = acacia_rhi::BufferDescriptor::labeled(
        "acacia.particles.gpu.events",
        events_bytes(capacity),
        acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST | acacia_rhi::BufferUsages::COPY_SRC,
    );
    let events = gpu.create_buffer(&events_desc)?;
    gpu.write_buffer(&events, 0, bytemuck::cast_slice(&header))?;
    Ok(events)
}

/// The byte offset of event kind `kind`'s region in a buffer of `capacity`
/// events per kind.
pub(super) fn event_region(kind: u64, capacity: u32) -> u64 {
    (EVENT_BASE + kind * u64::from(capacity) * EVENT_WORDS) * 4
}

/// A pool grown this frame. The old pool's particles move into the new one
/// before the frame's kernels run, and the old pool is released once the
/// frame is submitted.
pub(super) struct GrowCopy {
    old: ParticlePool,
    /// The replaced trigger events and their capacity per kind, when the
    /// grown pool records more events per kind.
    events: Option<(acacia_gpu::api::Buffer, u32)>,
    /// Dynamic offset of the uniform the grown pool compacts with.
    pub(super) compact: u32,
}

impl GrowCopy {
    /// Encode the move into `slot`'s grown pool: the particles and their
    /// trail history, the spawn counter (the next spawn's seed index) and the
    /// pending events. Slots past the old capacity start dead; the compaction
    /// that runs before the frame's steps rebuilds the alive and free lists.
    pub(super) fn encode(&self, encoder: &mut acacia_gpu::api::CommandEncoder, slot: &GpuEmitterSlot) {
        let (old, new) = (&self.old, &slot.main.pool);
        let kept = old.layout.particle_bytes();
        encoder.copy_buffer_to_buffer(&old.particles, 0, &new.particles, 0, kept);
        encoder.clear_buffer(&new.particles, kept, Some(new.layout.particle_bytes() - kept));
        if let (Some(old_dead), Some(new_dead)) = (&old.dead, &new.dead) {
            encoder.copy_buffer_to_buffer(old_dead, 4, new_dead, 4, 4);
        }
        if new.layout.trail {
            encoder.copy_buffer_to_buffer(&old.trails, 0, &new.trails, 0, old.layout.trail_bytes());
        }
        if let Some((events, capacity)) = &self.events {
            // The counts, then each kind's events; the new header keeps its
            // own capacity.
            encoder.copy_buffer_to_buffer(events, 0, &slot.events, 0, EVENT_CAPACITY * 4);
            for kind in 0..EVENT_KINDS {
                encoder.copy_buffer_to_buffer(
                    events,
                    event_region(kind, *capacity),
                    &slot.events,
                    event_region(kind, slot.events_capacity),
                    u64::from(*capacity) * EVENT_WORDS * 4,
                );
            }
        }
    }

    /// Return the old pool to `pool` once the frame that copied it is
    /// submitted.
    pub(super) fn release(self, pool: &mut BufferPool) {
        self.old.release(pool);
    }
}

/// Move `frame`'s particles into a pool that holds its larger request, as
/// far as the memory budget allows; the slot's own bytes count as free.
/// `None` when the budget grants no more than the pool holds: the slot keeps
/// its pool and does not ask again for this request.
pub(super) fn grow_slot(
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    frame: &EmitterFrame,
    budget_bytes: u64,
    index_count: u32,
) -> Result<Option<GrowCopy>, GpuError> {
    let Some(slot) = state.slots.get(&frame.id) else {
        return Ok(None);
    };
    let (held, capacity) = (slot.bytes(), slot.capacity());
    let cost = storage_cost(&frame.effect, &frame.children);
    let granted = grant(state, frame.requested, cost, budget_bytes, held);
    let Some(slot) = state.slots.get_mut(&frame.id) else {
        return Ok(None);
    };
    slot.requested = frame.requested;
    let Some(granted) = granted.filter(|&granted| granted > capacity) else {
        return Ok(None);
    };
    if granted < frame.requested {
        tracing::warn!(
            entity = ?frame.id.entity,
            requested = frame.requested,
            granted,
            "GPU particle emitter runs with fewer particles to fit the GPU memory budget"
        );
    }
    let layout = PoolLayout {
        capacity: granted,
        ..slot.main.layout()
    };
    let pool = ParticlePool::acquire(gpu, &mut state.pool, layout)?;
    let old = std::mem::replace(&mut slot.main.pool, pool);
    slot.main.groups.clear();
    let wanted = events_capacity(granted, &frame.effect);
    let events = if wanted == slot.events_capacity {
        None
    } else {
        let buffer = events_buffer(gpu, wanted)?;
        // The sub-emitter pools release from the events buffer.
        for child in slot.children.iter_mut().flatten() {
            child.slot.groups.clear();
        }
        Some((
            std::mem::replace(&mut slot.events, buffer),
            std::mem::replace(&mut slot.events_capacity, wanted),
        ))
    };
    Ok(Some(GrowCopy {
        old,
        events,
        compact: state.ring.push(&clear_step(granted, index_count)),
    }))
}
