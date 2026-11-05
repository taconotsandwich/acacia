use super::*;
use crate::{TweenId, TweenOutcome};
use hashbrown::HashMap;

/// One output's place in the queue, kept across deliveries while a writer lives
/// so that sampling each tick touches no reference count and no hash table.
struct OutputSlot {
    /// The output this slot serves, or zero when vacant.
    id: u64,
    callback: Option<OutputCallback>,
    /// Position in `pending`, meaningful only if the sample there names this slot.
    pending_at: u32,
    /// Samples held in `pending` and `delivering`.
    queued: u32,
    /// No writer remains, so the slot goes with its last sample.
    retired: bool,
}

#[derive(Clone, Copy)]
struct OutputSample {
    slot: u32,
    kind: TweenValueKind,
    components: [f32; 4],
    playback: TweenId,
    order: u64,
}

pub(crate) struct OutputDelivery {
    lent: LentCallback,
    kind: TweenValueKind,
    components: [f32; 4],
    playback: TweenId,
}

/// A callback out of its slot while it runs. Calling it needs the world, which
/// holds the queue, so it can't stay borrowed there; lending it rather than
/// cloning it spares a locked reference count update on each delivery.
pub(crate) struct LentCallback {
    slot: u32,
    output: u64,
    callback: OutputCallback,
}

pub(crate) struct OutputQueue {
    pending: Vec<OutputSample>,
    delivering: Vec<OutputSample>,
    /// Samples at the front of `delivering` already handed out.
    delivered: usize,
    /// Whether `pending` is ordered by last write, which only a rewrite breaks.
    in_order: bool,
    slots: Vec<OutputSlot>,
    vacant: Vec<u32>,
    /// Authoritative, for outputs whose stored position belongs to another world.
    indices: HashMap<u64, u32>,
    order: u64,
    pub preview_writers: usize,
}
impl OutputQueue {
    pub fn new(capacity: usize) -> Self {
        Self {
            pending: Vec::with_capacity(capacity),
            delivering: Vec::with_capacity(capacity),
            delivered: 0,
            in_order: true,
            slots: Vec::with_capacity(capacity),
            vacant: Vec::with_capacity(capacity),
            indices: HashMap::with_capacity(capacity),
            order: 0,
            preview_writers: 0,
        }
    }
    fn slot_of(&self, state: &OutputState) -> Option<u32> {
        let stored = state.slot.load(Ordering::Relaxed);
        if self
            .slots
            .get(stored as usize)
            .is_some_and(|slot| slot.id == state.id)
        {
            return Some(stored);
        }
        let found = *self.indices.get(&state.id)?;
        state.slot.store(found, Ordering::Relaxed);
        Some(found)
    }
    fn pending_position(&self, index: u32) -> Option<usize> {
        let position = self.slots[index as usize].pending_at as usize;
        self.pending
            .get(position)
            .is_some_and(|sample| sample.slot == index)
            .then_some(position)
    }
    fn occupy(&mut self, target: &OutputTarget) -> u32 {
        let slot = OutputSlot {
            id: target.state.id,
            callback: Some(target.callback.clone()),
            pending_at: u32::MAX,
            queued: 0,
            retired: false,
        };
        let index = if let Some(index) = self.vacant.pop() {
            self.slots[index as usize] = slot;
            index
        } else {
            self.slots.push(slot);
            (self.slots.len() - 1) as u32
        };
        self.indices.insert(target.state.id, index);
        target.state.slot.store(index, Ordering::Relaxed);
        index
    }
    fn vacate(&mut self, index: u32) -> Option<OutputCallback> {
        let slot = &mut self.slots[index as usize];
        self.indices.remove(&slot.id);
        slot.id = 0;
        self.vacant.push(index);
        slot.callback.take()
    }
    pub fn contains(&self, state: &OutputState) -> bool {
        self.slot_of(state)
            .is_some_and(|index| self.pending_position(index).is_some())
    }
    pub fn pending_count(&self) -> usize {
        self.pending.len() + self.delivering.len() - self.delivered
    }
    pub fn write(
        &mut self,
        target: &OutputTarget,
        value: &TweenValue,
        playback: TweenId,
    ) -> Result<(), TweenOutcome> {
        if value.kind() != target.state.kind() || !value.storable() {
            return Err(TweenOutcome::BindingInvalidated);
        }
        let slot = self.slot_of(&target.state);
        let queued_at = slot.and_then(|index| self.pending_position(index));
        // Admission reserves room for one latest value per live output writer.
        if queued_at.is_none() && self.pending.len() == self.pending.capacity() {
            return Err(TweenOutcome::BindingInvalidated);
        }
        let index = slot.unwrap_or_else(|| self.occupy(target));
        let slot = &mut self.slots[index as usize];
        // Writers of one output may hold distinct managed callback ids.
        if !slot
            .callback
            .as_ref()
            .is_some_and(|callback| callback.same(&target.callback))
        {
            slot.callback = Some(target.callback.clone());
        }
        // A write with no playback behind it is a preview's: nothing will
        // release it later, so it leaves with its sample.
        slot.retired = !playback.is_valid();
        let position = if let Some(position) = queued_at {
            self.in_order = false;
            position
        } else {
            let position = self.pending.len();
            slot.pending_at = position as u32;
            slot.queued += 1;
            self.pending.push(OutputSample {
                slot: index,
                kind: target.state.kind(),
                components: [0.0; 4],
                playback,
                order: 0,
            });
            position
        };
        // Filled where it stays, for the reason given on `interpolate_to`.
        let sample = &mut self.pending[position];
        value.store_components(&mut sample.components);
        sample.playback = playback;
        sample.order = self.order;
        self.order = self.order.wrapping_add(1);
        target.state.write(&sample.components);
        Ok(())
    }
    /// A writer of this output ended. Other live writers take a new slot on their
    /// next write, which keeps a slot from outliving the callback id it holds.
    pub fn release(&mut self, id: u64) {
        let Some(&index) = self.indices.get(&id) else {
            return;
        };
        let slot = &mut self.slots[index as usize];
        slot.retired = true;
        if slot.queued == 0 {
            self.vacate(index);
        }
    }
    fn forget(&mut self, index: u32) {
        let slot = &mut self.slots[index as usize];
        slot.queued -= 1;
        if slot.retired && slot.queued == 0 {
            self.vacate(index);
        }
    }
    pub fn reset_playbacks(&mut self) {
        let mut delivering = std::mem::take(&mut self.delivering);
        delivering.drain(..self.delivered);
        self.delivered = 0;
        delivering.retain(|sample| {
            let keep = !sample.playback.is_valid();
            if !keep {
                self.forget(sample.slot);
            }
            keep
        });
        self.delivering = delivering;
        let mut pending = std::mem::take(&mut self.pending);
        pending.retain(|sample| {
            let keep = !sample.playback.is_valid();
            if !keep {
                self.forget(sample.slot);
            }
            keep
        });
        for (position, sample) in pending.iter().enumerate() {
            self.slots[sample.slot as usize].pending_at = position as u32;
        }
        self.pending = pending;
    }
    pub fn begin_dispatch(&mut self) -> usize {
        // Preserve pending preview restorations across reentrant reset. A
        // newer restoration for the same target supersedes its old sample.
        for position in self.delivered..self.delivering.len() {
            let sample = self.delivering[position];
            if self.pending_position(sample.slot).is_some() {
                self.slots[sample.slot as usize].queued -= 1;
                continue;
            }
            self.slots[sample.slot as usize].pending_at = self.pending.len() as u32;
            self.pending.push(sample);
            self.in_order = false;
        }
        self.delivering.clear();
        self.delivered = 0;
        std::mem::swap(&mut self.pending, &mut self.delivering);
        if !self.in_order {
            self.delivering.sort_unstable_by_key(|sample| sample.order);
            self.in_order = true;
        }
        self.delivering.len()
    }
    /// Returns a callback `pop` lent. It is dropped instead if its slot moved on,
    /// or a write during the call already gave the slot one.
    pub fn give_back(&mut self, lent: LentCallback) {
        let slot = &mut self.slots[lent.slot as usize];
        if slot.id == lent.output && slot.callback.is_none() {
            slot.callback = Some(lent.callback);
        }
    }
    /// The callback for a delivery that can't simply take it from its slot.
    #[cold]
    fn share_or_release(&mut self, index: u32) -> OutputCallback {
        let slot = &mut self.slots[index as usize];
        let callback = if slot.queued != 0 {
            // A later sample can be delivered before this callback returns.
            slot.callback.clone()
        } else {
            self.vacate(index)
        };
        callback.expect("queued samples keep their slot")
    }
    pub fn pop(&mut self) -> Option<OutputDelivery> {
        let sample = *self.delivering.get(self.delivered)?;
        self.delivered += 1;
        let slot = &mut self.slots[sample.slot as usize];
        slot.queued -= 1;
        let output = slot.id;
        // Taken here rather than joining the other two cases below: moving it out of
        // a value they share reads that value back whole just after it was written.
        let callback = if slot.queued == 0 && !slot.retired {
            slot.callback
                .take()
                .expect("queued samples keep their slot")
        } else {
            self.share_or_release(sample.slot)
        };
        Some(OutputDelivery {
            lent: LentCallback {
                slot: sample.slot,
                output,
                callback,
            },
            kind: sample.kind,
            components: sample.components,
            playback: sample.playback,
        })
    }
}

impl OutputDelivery {
    pub fn dispatch(
        self,
        world: &mut World,
        sink: &mut impl crate::dispatch::Sink,
    ) -> LentCallback {
        match &self.lent.callback {
            OutputCallback::Native(callback) => {
                crate::dispatch::invoke(sink, self.playback, || {
                    callback(world, TweenValue::from_stored(self.kind, self.components))
                })
            }
            #[cfg(feature = "ffi")]
            OutputCallback::Managed(id) => {
                world
                    .get_resource_mut::<crate::CompletionQueueFfi>()
                    .expect("initialized queue")
                    .pending
                    .push_back(crate::TweenCompletedFfiEntry {
                        tween_id_index: self.playback.slot.index,
                        tween_id_generation: self.playback.slot.generation,
                        entity_bits: self.playback.session,
                        callback_id: *id,
                        invoke: 5,
                        value_kind: self.kind as u8,
                        value: self.components,
                    });
            }
        }
        self.lent
    }
}
