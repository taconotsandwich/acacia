use super::*;
use crate::{TweenId, TweenOutcome};
use acacia_ecs::Resource;
use hashbrown::HashMap;

pub(crate) struct OutputSample {
    target: OutputTarget,
    value: TweenValue,
    playback: TweenId,
    order: u64,
}

pub(crate) struct OutputQueue {
    pending: Vec<OutputSample>,
    delivering: Vec<OutputSample>,
    indices: HashMap<u64, usize>,
    order: u64,
    pub preview_writers: usize,
}
impl Resource for OutputQueue {}
impl OutputQueue {
    pub fn new(capacity: usize) -> Self {
        Self {
            pending: Vec::with_capacity(capacity),
            delivering: Vec::with_capacity(capacity),
            indices: HashMap::with_capacity(capacity),
            order: 0,
            preview_writers: 0,
        }
    }
    pub fn contains(&self, id: u64) -> bool {
        self.indices.contains_key(&id)
    }
    pub fn pending_count(&self) -> usize {
        self.pending.len() + self.delivering.len()
    }
    pub fn write(
        &mut self,
        target: &OutputTarget,
        value: TweenValue,
        playback: TweenId,
    ) -> Result<(), TweenOutcome> {
        let value = value
            .validated()
            .filter(|v| v.kind() == target.state.read().kind())
            .ok_or(TweenOutcome::BindingInvalidated)?;
        let sample = OutputSample {
            target: target.clone(),
            value,
            playback,
            order: self.order,
        };
        self.order = self.order.wrapping_add(1);
        if let Some(&index) = self.indices.get(&target.state.id) {
            self.pending[index] = sample;
        } else {
            // Admission reserves room for one latest value per live output writer.
            if self.pending.len() == self.pending.capacity() {
                return Err(TweenOutcome::BindingInvalidated);
            }
            self.indices.insert(target.state.id, self.pending.len());
            self.pending.push(sample);
        }
        target.state.write(value);
        Ok(())
    }
    pub fn reset_playbacks(&mut self) {
        self.pending.retain(|sample| !sample.playback.is_valid());
        self.delivering.retain(|sample| !sample.playback.is_valid());
        self.indices.clear();
        for (index, sample) in self.pending.iter().enumerate() {
            self.indices.insert(sample.target.state.id, index);
        }
    }
    pub fn begin_dispatch(&mut self) -> usize {
        // Preserve pending preview restorations across reentrant reset. A
        // newer restoration for the same target supersedes its old sample.
        while let Some(sample) = self.delivering.pop() {
            if self.indices.contains_key(&sample.target.state.id) {
                continue;
            }
            self.indices
                .insert(sample.target.state.id, self.pending.len());
            self.pending.push(sample);
        }
        std::mem::swap(&mut self.pending, &mut self.delivering);
        self.indices.clear();
        self.delivering
            .sort_unstable_by_key(|sample| std::cmp::Reverse(sample.order));
        self.delivering.len()
    }
    pub fn pop(&mut self) -> Option<OutputSample> {
        self.delivering.pop()
    }
}

impl OutputSample {
    pub fn dispatch(self, world: &mut World, sink: &mut impl crate::dispatch::Sink) {
        match self.target.callback {
            OutputCallback::Native(callback) => {
                crate::dispatch::invoke(sink, self.playback, || callback(world, self.value))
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
                        callback_id: id,
                        invoke: 5,
                        value_kind: self.value.kind() as u8,
                        value: self.value.components(),
                    });
            }
        }
    }
}
