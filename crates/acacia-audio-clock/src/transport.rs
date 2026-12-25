use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};
use std::task::Waker;

use crossbeam_utils::atomic::AtomicCell;

#[derive(Debug, Default)]
struct Listener {
    waker: Mutex<Option<Waker>>,
    told: AtomicBool,
}

impl Listener {
    fn tell(&self) {
        if self.told.swap(true, Ordering::SeqCst) {
            return;
        }
        let waker = self.waker.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn forget(&self) {
        if self.told.load(Ordering::Acquire) {
            self.told.store(false, Ordering::SeqCst);
        }
    }

    fn set_waker(&self, waker: Waker) {
        *self.waker.lock().unwrap_or_else(PoisonError::into_inner) = Some(waker);
        self.told.store(false, Ordering::SeqCst);
    }
}

#[derive(Debug)]
pub struct RuntimeSender<T>(Arc<Mutex<rtrb::Producer<T>>>, Arc<Listener>);

impl<T> Clone for RuntimeSender<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0), Arc::clone(&self.1))
    }
}

#[derive(Debug)]
pub struct RuntimeReceiver<T> {
    consumer: rtrb::Consumer<T>,
    listener: Arc<Listener>,
}

pub fn runtime_channel<T>(capacity: usize) -> (RuntimeSender<T>, RuntimeReceiver<T>) {
    let (producer, consumer) = rtrb::RingBuffer::new(capacity.max(1));
    let listener = Arc::new(Listener::default());
    (
        RuntimeSender(Arc::new(Mutex::new(producer)), Arc::clone(&listener)),
        RuntimeReceiver { consumer, listener },
    )
}

impl<T> RuntimeSender<T> {
    #[allow(clippy::result_large_err)]
    pub fn try_send(&self, command: T) -> Result<(), T> {
        // Producers are game-side clients. Contention reports backpressure;
        // the render consumer never touches this mutex.
        let pushed = {
            let Ok(mut producer) = self.0.try_lock() else {
                return Err(command);
            };
            if producer.is_abandoned() {
                return Err(command);
            }
            producer.push(command).map_err(|rtrb::PushError::Full(command)| command)
        };
        if pushed.is_ok() {
            self.1.tell();
        }
        pushed
    }

    /// Wake `waker` when commands wait to be popped. Woken once for what
    /// waits, and again only after [`RuntimeReceiver::pop`] drains.
    pub fn set_waker(&self, waker: Waker) {
        self.1.set_waker(waker);
        let waiting = {
            let producer = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            !producer.is_abandoned() && producer.slots() < producer.buffer().capacity()
        };
        if waiting {
            self.1.tell();
        }
    }
}

impl<T> RuntimeReceiver<T> {
    pub fn pop(&mut self) -> Result<T, rtrb::PopError> {
        self.listener.forget();
        self.consumer.pop()
    }

    pub fn slots(&self) -> usize {
        self.consumer.slots()
    }

    pub fn is_empty(&self) -> bool {
        self.consumer.is_empty()
    }

    pub fn is_abandoned(&self) -> bool {
        self.consumer.is_abandoned()
    }
}

/// A single-value handoff that never blocks either side.
///
/// A boxed value is pointer-sized, so the cell swaps it with one atomic
/// instruction. Replacing an unread value drops it on the publishing thread.
pub struct Mailbox<T> {
    cell: AtomicCell<Option<Box<T>>>,
    has_value: AtomicBool,
    listener: Listener,
}

impl<T> Default for Mailbox<T> {
    fn default() -> Self {
        const { assert!(AtomicCell::<Option<Box<T>>>::is_lock_free()) };
        Self {
            cell: AtomicCell::new(None),
            has_value: AtomicBool::new(false),
            listener: Listener::default(),
        }
    }
}

impl<T> Mailbox<T> {
    /// Publish `value` off the callback, dropping any unread one here.
    pub fn put(&self, value: Box<T>) {
        self.has_value.store(true, Ordering::SeqCst);
        drop(self.cell.swap(Some(value)));
        self.listener.tell();
    }

    /// The callback sends the taken box through reclamation after applying it.
    pub fn take(&self) -> Option<Box<T>> {
        self.listener.forget();
        self.has_value.store(false, Ordering::SeqCst);
        self.cell.take()
    }

    /// Wake `waker` when a value waits to be taken. Woken once for what waits,
    /// and again only after [`Self::take`].
    pub fn set_waker(&self, waker: Waker) {
        self.listener.set_waker(waker);
        if self.has_value.load(Ordering::SeqCst) {
            self.listener.tell();
        }
    }
}

#[cfg(test)]
#[path = "tests/transport/mod.rs"]
mod tests;
