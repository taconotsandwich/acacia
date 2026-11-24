use std::sync::{Arc, Mutex};

use crossbeam_utils::atomic::AtomicCell;

#[derive(Debug)]
pub struct RuntimeSender<T>(Arc<Mutex<rtrb::Producer<T>>>);

impl<T> Clone for RuntimeSender<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

pub type RuntimeReceiver<T> = rtrb::Consumer<T>;

pub fn runtime_channel<T>(capacity: usize) -> (RuntimeSender<T>, RuntimeReceiver<T>) {
    let (producer, consumer) = rtrb::RingBuffer::new(capacity.max(1));
    (RuntimeSender(Arc::new(Mutex::new(producer))), consumer)
}

impl<T> RuntimeSender<T> {
    #[allow(clippy::result_large_err)]
    pub fn try_send(&self, command: T) -> Result<(), T> {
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

impl<T> Mailbox<T> {
    /// Publish `value` off the callback, dropping any unread one here.
    pub fn put(&self, value: Box<T>) {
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
