use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Arc, Mutex};

use crate::mixer::graph::BusGraph;
use crate::state::RuntimeAudioCommand;

#[derive(Clone, Debug)]
pub(crate) struct RuntimeSender(Arc<Mutex<rtrb::Producer<RuntimeAudioCommand>>>);

pub(crate) type RuntimeReceiver = rtrb::Consumer<RuntimeAudioCommand>;

pub(crate) fn runtime_channel(capacity: usize) -> (RuntimeSender, RuntimeReceiver) {
    let (producer, consumer) = rtrb::RingBuffer::new(capacity.max(1));
    (RuntimeSender(Arc::new(Mutex::new(producer))), consumer)
}

impl RuntimeSender {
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

#[derive(Debug)]
pub(crate) struct RuntimeUpdate {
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

pub(crate) struct Mailbox<T: Send>(AtomicPtr<T>);

impl<T: Send> Default for Mailbox<T> {
    fn default() -> Self {
        Self(AtomicPtr::new(std::ptr::null_mut()))
    }
}

pub(crate) type RuntimeMailbox = Mailbox<RuntimeUpdate>;

impl RuntimeMailbox {
    pub(crate) fn publish(&self, generation: u64, receiver: RuntimeReceiver, graph: Box<BusGraph>) {
        self.put(Box::new(RuntimeUpdate {
            generation,
            receiver: Some(receiver),
            graph: Some(graph),
        }));
    }
}

impl<T: Send> Mailbox<T> {
    pub(crate) fn put(&self, value: Box<T>) {
        let next = Box::into_raw(value);
        let previous = self.0.swap(next, Ordering::AcqRel);
        if !previous.is_null() {
            // Each swap transfers exclusive ownership of the previous box.
            // Publishing and replacing an unread update happen off callback.
            // SAFETY: only `put` stores into the slot, and always a pointer from
            // `Box::into_raw`; this swap removed `previous` from the slot, so no
            // other `put` or `take` can reach it and this call frees it once.
            unsafe {
                drop(Box::from_raw(previous));
            }
        }
    }

    pub(crate) fn take(&self) -> Option<Box<T>> {
        let update = self.0.swap(std::ptr::null_mut(), Ordering::AcqRel);
        if update.is_null() {
            None
        } else {
            // Only the successful swap owns this allocation. The callback
            // sends the emptied box through reclamation after applying it.
            // SAFETY: `update` is non-null, so `put` stored it from
            // `Box::into_raw`; this swap left null behind, so no other `take`
            // or `put` can reach it and the box is rebuilt exactly once.
            Some(unsafe { Box::from_raw(update) })
        }
    }
}

impl<T: Send> Drop for Mailbox<T> {
    fn drop(&mut self) {
        drop(self.take());
    }
}

#[cfg(test)]
#[path = "tests/transport/mod.rs"]
mod tests;
