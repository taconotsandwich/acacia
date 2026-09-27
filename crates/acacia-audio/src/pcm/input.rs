use super::{
    AudioPcmFormat, AudioPcmOptions, AudioPcmRead, AudioPcmSubscription, MAX_SUBSCRIPTIONS, Shared,
    Tap,
};
use crate::{AudioError, DspClock};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

struct Update {
    slot: usize,
    tap: Box<Tap>,
}

pub(crate) struct Control {
    source_finished: Arc<AtomicBool>,
    updates: crossbeam_channel::Sender<Update>,
    retired: rtrb::Consumer<Box<Tap>>,
    slots: [Option<Arc<Shared>>; MAX_SUBSCRIPTIONS],
    format: AudioPcmFormat,
    clock: Arc<DspClock>,
}

pub(crate) struct Writer {
    source_finished: Arc<AtomicBool>,
    updates: crossbeam_channel::Receiver<Update>,
    retired: rtrb::Producer<Box<Tap>>,
    slots: [Option<Box<Tap>>; MAX_SUBSCRIPTIONS],
}

pub(crate) fn channel(format: AudioPcmFormat, clock: Arc<DspClock>) -> (Control, Writer) {
    let (updates, receiver) = crossbeam_channel::bounded(MAX_SUBSCRIPTIONS);
    let (retired, reclaim) = rtrb::RingBuffer::new(MAX_SUBSCRIPTIONS);
    let source_finished = Arc::new(AtomicBool::new(false));
    (
        Control {
            source_finished: Arc::clone(&source_finished),
            updates,
            retired: reclaim,
            slots: std::array::from_fn(|_| None),
            format,
            clock,
        },
        Writer {
            source_finished,
            updates: receiver,
            retired,
            slots: std::array::from_fn(|_| None),
        },
    )
}

impl Control {
    pub(crate) fn drain(&mut self) {
        while let Ok(tap) = self.retired.pop() {
            drop(tap);
        }
    }

    pub(crate) fn finish(&mut self) {
        self.source_finished.store(true, Ordering::Release);
        for shared in self.slots.iter().flatten() {
            shared.finish();
        }
        self.drain();
    }

    pub(crate) fn subscribe(
        &mut self,
        options: AudioPcmOptions,
    ) -> Result<AudioPcmSubscription, AudioError> {
        self.drain();
        if self.source_finished.load(Ordering::Acquire) {
            return Err(AudioError::InvalidParameter {
                name: "input",
                reason: "capture has ended",
            });
        }
        let slot = self
            .slots
            .iter()
            .position(|entry| {
                entry
                    .as_ref()
                    .is_none_or(|shared| shared.closed() || shared.finished())
            })
            .ok_or(AudioError::InvalidParameter {
                name: "subscription",
                reason: "the input already has eight PCM subscribers",
            })?;
        let (tap, reader) = super::subscribe(self.format, Arc::clone(&self.clock), options)?;
        let shared = tap.shared();
        self.updates
            .try_send(Update {
                slot,
                tap: Box::new(tap),
            })
            .map_err(|_| AudioError::CommandQueueFull)?;
        self.slots[slot] = Some(shared);
        if self.source_finished.load(Ordering::Acquire) {
            self.slots[slot]
                .as_ref()
                .expect("installed subscription")
                .finish();
        }
        Ok(reader)
    }
}

impl Writer {
    /// Bounded queue work only. Full reclamation queues delay installation
    /// or retirement; boxes stay owned here until the game drains them.
    pub(crate) fn write(&mut self, samples: &[f32], timestamp: AudioPcmRead) {
        if self.source_finished.load(Ordering::Acquire) {
            return;
        }
        for slot in &mut self.slots {
            if self.retired.slots() == 0 {
                break;
            }
            if slot
                .as_ref()
                .is_some_and(|tap| tap.shared.closed() || tap.shared.finished())
            {
                let tap = slot.take().expect("closed subscriber");
                let result = self.retired.push(tap);
                debug_assert!(result.is_ok());
            }
        }
        for _ in 0..MAX_SUBSCRIPTIONS {
            if self.retired.slots() == 0 {
                break;
            }
            let Ok(update) = self.updates.try_recv() else {
                break;
            };
            if let Some(old) = self.slots[update.slot].replace(update.tap) {
                old.shared.finish();
                let result = self.retired.push(old);
                debug_assert!(result.is_ok());
            }
        }
        for tap in self.slots.iter_mut().flatten() {
            tap.write_stamped(samples, timestamp);
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.source_finished.store(true, Ordering::Release);
        for tap in self.slots.iter().flatten() {
            tap.shared.finish();
        }
        // Source teardown runs off the callback; also finish installations
        // queued after the last captured block.
        while let Ok(update) = self.updates.try_recv() {
            update.tap.shared.finish();
        }
    }
}
