use std::sync::{Arc, Mutex};

use crossbeam_utils::atomic::AtomicCell;

use crate::mixer::graph::BusGraph;

use crate::state::RuntimeAudioCommand;

#[derive(Clone, Debug)]
pub struct RuntimeSender(Arc<Mutex<rtrb::Producer<RuntimeAudioCommand>>>);

pub type RuntimeReceiver = rtrb::Consumer<RuntimeAudioCommand>;

pub fn runtime_channel(capacity: usize) -> (RuntimeSender, RuntimeReceiver) {
    let (producer, consumer) = rtrb::RingBuffer::new(capacity.max(1));
    (RuntimeSender(Arc::new(Mutex::new(producer))), consumer)
}

impl RuntimeSender {
    test_access! {
        #[allow(clippy::result_large_err)]
        pub(crate) fn try_send(&self, command: RuntimeAudioCommand) -> Result<(), RuntimeAudioCommand> {
            // Producers are game-side clients. Contention reports backpressure;
            // the callback owns the consumer and never touches this mutex.
            let Ok(mut producer) = self.0.try_lock() else {
                return Err(command);
            };
            if producer.is_abandoned() {
                return Err(command);
            }
            producer
                .push(command)
                .map_err(|rtrb::PushError::Full(command)| command)
        }
    }
}

#[derive(Debug)]
pub struct RuntimeUpdate {
    pub(crate) generation: u64,
    pub(crate) receiver: Option<RuntimeReceiver>,
    pub(crate) graph: Option<Box<BusGraph>>,
}

impl Drop for RuntimeUpdate {
    fn drop(&mut self) {
        if let Some(receiver) = &mut self.receiver {
            while let Ok(queued) = receiver.pop() {
                queued
                    .command
                    .report_retired(crate::PlaybackState::Stopped, 0);
            }
        }
    }
}

/// A single-value handoff that never blocks either side.
///
/// A boxed value is pointer-sized, so the cell swaps it with one atomic
/// instruction. Replacing an unread value drops it on the publishing thread.
pub struct Mailbox<T>(AtomicCell<Option<Box<T>>>);

impl<T> Default for Mailbox<T> {
    fn default() -> Self {
        const { assert!(AtomicCell::<Option<Box<T>>>::is_lock_free()) };
        Self(AtomicCell::new(None))
    }
}

pub type RuntimeMailbox = Mailbox<RuntimeUpdate>;

impl RuntimeMailbox {
    pub fn publish(&self, generation: u64, receiver: RuntimeReceiver, graph: Box<BusGraph>) {
        self.put(Box::new(RuntimeUpdate {
            generation,
            receiver: Some(receiver),
            graph: Some(graph),
        }));
    }
}

impl<T> Mailbox<T> {
    /// Publish `value` off the callback, dropping any unread one here.
    pub(crate) fn put(&self, value: Box<T>) {
        drop(self.0.swap(Some(value)));
    }

    /// The callback sends the taken box through reclamation after applying it.
    pub fn take(&self) -> Option<Box<T>> {
        self.0.take()
    }
}

#[cfg(test)]
#[path = "tests/transport/mod.rs"]
mod tests;
