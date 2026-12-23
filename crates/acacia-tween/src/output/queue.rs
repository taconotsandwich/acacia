use super::*;
use crate::{TweenError, TweenId, TweenOutcome, capacity::reserved, value_ops};
use acacia_value::{Value, ValueShape};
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
    kind: ValueShape,
    components: [f32; 4],
    playback: TweenId,
    order: u64,
}

/// One delivery, filled in place because moving it reads the whole thing back
/// right after it was written, which waits for every older store to reach the cache.
///
/// Its callback is out of its slot while it runs. Calling it needs the world, which
/// holds the queue, so it can't stay borrowed there; lending it rather than cloning
/// it spares a locked reference count update on each delivery.
pub(crate) struct OutputDelivery {
    slot: u32,
    output: u64,
    callback: Option<OutputCallback>,
    kind: ValueShape,
    components: [f32; 4],
    playback: TweenId,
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
    pub fn new(capacity: usize) -> Result<Self, TweenError> {
        let mut indices = HashMap::new();
        indices.try_reserve(capacity).map_err(|_| TweenError::Allocation)?;
        Ok(Self {
            pending: reserved(capacity)?,
            delivering: reserved(capacity)?,
            delivered: 0,
            in_order: true,
            slots: reserved(capacity)?,
            vacant: reserved(capacity)?,
            indices,
            order: 0,
            preview_writers: 0,
        })
    }
    /// `hint` is where this writer last found its output. Slots get reused, so it
    /// only counts if the slot still holds that output.
    fn slot_of(&self, id: u64, hint: &AtomicU32) -> Option<u32> {
        let stored = hint.load(Ordering::Relaxed);
        if self.slots.get(stored as usize).is_some_and(|slot| slot.id == id) {
            return Some(stored);
        }
        let found = *self.indices.get(&id)?;
        hint.store(found, Ordering::Relaxed);
        Some(found)
    }
    #[inline(always)]
    fn pending_position(&self, index: u32) -> Option<usize> {
        let position = self.slots[index as usize].pending_at as usize;
        self.pending
            .get(position)
            .is_some_and(|sample| sample.slot == index)
            .then_some(position)
    }
    fn occupy(&mut self, target: &OutputTarget, hint: &AtomicU32) -> u32 {
        let slot = OutputSlot {
            id: target.id,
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
        self.indices.insert(target.id, index);
        hint.store(index, Ordering::Relaxed);
        index
    }
    fn vacate(&mut self, index: u32) -> Option<OutputCallback> {
        let slot = &mut self.slots[index as usize];
        self.indices.remove(&slot.id);
        slot.id = 0;
        self.vacant.push(index);
        slot.callback.take()
    }
    pub fn contains(&self, id: u64) -> bool {
        self.indices
            .get(&id)
            .is_some_and(|&index| self.pending_position(index).is_some())
    }
    pub fn pending_count(&self) -> usize {
        self.pending.len() + self.delivering.len() - self.delivered
    }
    pub fn write(
        &mut self,
        target: &OutputTarget,
        hint: &AtomicU32,
        value: &Value,
        playback: TweenId,
    ) -> Result<(), TweenOutcome> {
        if !value.is_finite() || !value_ops::is_tween_shape(value.shape()) {
            return Err(TweenOutcome::BindingInvalidated);
        }
        let slot = self.slot_of(target.id, hint);
        let queued_at = slot.and_then(|index| self.pending_position(index));
        // Admission reserves room for one latest value per live output writer.
        if queued_at.is_none() && self.pending.len() == self.pending.capacity() {
            return Err(TweenOutcome::BindingInvalidated);
        }
        let index = slot.unwrap_or_else(|| self.occupy(target, hint));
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
        let order = self.order;
        self.order = order.wrapping_add(1);
        let mut components = [0.0; 4];
        value_ops::store_components(value, &mut components);
        if let Some(position) = queued_at {
            self.in_order = false;
            let sample = &mut self.pending[position];
            sample.components = components;
            sample.playback = playback;
            sample.order = order;
        } else {
            slot.pending_at = self.pending.len() as u32;
            slot.queued += 1;
            self.pending.push(OutputSample {
                slot: index,
                kind: value.shape(),
                components,
                playback,
                order,
            });
        }
        target.state.write(&components);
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
    #[inline(always)]
    pub fn give_back(&mut self, delivery: &mut OutputDelivery) {
        let Some(callback) = delivery.callback.take() else {
            return;
        };
        let slot = &mut self.slots[delivery.slot as usize];
        if slot.id == delivery.output && slot.callback.is_none() {
            slot.callback = Some(callback);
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
    /// Fills `delivery` with the next sample, or returns false if none remain.
    #[inline(always)]
    pub fn pop(&mut self, delivery: &mut OutputDelivery) -> bool {
        let Some(&OutputSample {
            slot: index,
            kind,
            components,
            playback,
            ..
        }) = self.delivering.get(self.delivered)
        else {
            return false;
        };
        self.delivered += 1;
        let slot = &mut self.slots[index as usize];
        slot.queued -= 1;
        delivery.slot = index;
        delivery.output = slot.id;
        delivery.kind = kind;
        delivery.components = components;
        delivery.playback = playback;
        // Taken here rather than joining the other two cases below: moving it out of
        // a value they share reads that value back whole just after it was written.
        let callback = if slot.queued == 0 && !slot.retired {
            slot.callback.take()
        } else {
            Some(self.share_or_release(index))
        };
        // Dropping in place would call out just to find `give_back` left this empty.
        if let Some(previous) = std::mem::replace(&mut delivery.callback, callback) {
            drop(previous);
        }
        true
    }
}

impl OutputDelivery {
    pub fn vacant() -> Self {
        Self {
            slot: 0,
            output: 0,
            callback: None,
            kind: ValueShape::Float,
            components: [0.0; 4],
            playback: TweenId::INVALID,
        }
    }
    pub fn dispatch(&self, world: &mut World, sink: &mut impl crate::dispatch::Sink) {
        match self.callback.as_ref().expect("popped deliveries hold one") {
            OutputCallback::Native(callback) => crate::dispatch::invoke(sink, self.playback, || {
                callback(world, value_ops::from_stored(self.kind, self.components))
            }),
            #[cfg(feature = "script-bridge")]
            OutputCallback::Managed(id) => {
                let mut draft = acacia_events::EventDraft::new(
                    acacia_events::EventId::TWEEN_OUTPUT,
                    acacia_events::EventPhase::End,
                );
                draft.value_shape = Some(acacia_events::ValueShape::List);
                draft.target_id = u64::from(self.playback.slot.index);
                draft.subject_u64 = *id;
                draft.u64_aux = self.playback.session;
                draft.u32_0 = self.playback.slot.generation;
                draft.u32_1 = 5;
                draft.flags = u32::from(self.kind as u8);
                draft.f32_0 = self.components[0];
                draft.f32_1 = self.components[1];
                draft.f32_2 = self.components[2];
                draft.f32_3 = self.components[3];
                acacia_events::EngineEventQueue::ensure_mut(world).push(draft);
            }
        }
    }
}
