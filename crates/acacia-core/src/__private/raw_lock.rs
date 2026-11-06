//! The raw locks behind `__private::sync` when `std` is disabled.

use core::hint::spin_loop;
use core::mem::forget;
use lock_api::GuardSend;
use portable_atomic::{AtomicUsize, Ordering};

pub struct RawMutex(spin::Mutex<()>);

// SAFETY: `spin::Mutex` provides mutual exclusion, acquiring when locked and
// releasing in `force_unlock`. The guard state is empty, so forgetting it and
// moving or dropping a locked mutex touch nothing else.
unsafe impl lock_api::RawMutex for RawMutex {
    const INIT: Self = Self(spin::Mutex::new(()));

    type Guard = GuardSend;

    fn lock(&self) -> GuardSend {
        forget(self.0.lock());
        GuardSend::new()
    }

    fn try_lock(&self) -> Option<GuardSend> {
        self.0.try_lock().map(|guard| {
            forget(guard);
            GuardSend::new()
        })
    }

    unsafe fn unlock(&self, _guard: GuardSend) {
        // SAFETY: the caller's guard state proves this mutex is held, and the
        // spin guard that locked it was forgotten, so nothing else releases it.
        unsafe { self.0.force_unlock() }
    }

    fn is_locked(&self) -> bool {
        self.0.is_locked()
    }
}

const WRITER: usize = 1;
const READER: usize = 2;

/// Holds [`WRITER`], or the number of shared holders in units of [`READER`].
///
/// `spin::RwLock` can't sit underneath: its `force_write_unlock` debug-asserts
/// that no reader bits are set, while a contending `try_read` sets them for a
/// moment. The assertion then panics with the lock still held.
pub struct RawRwLock(AtomicUsize);

// SAFETY: shared acquisitions only add to the state while `WRITER` is clear, and
// the exclusive one only moves it from zero to `WRITER`. Every acquisition uses
// `Acquire` and every release `Release`. The guard state is empty, so forgetting
// it and moving or dropping a locked lock touch nothing else.
unsafe impl lock_api::RawRwLock for RawRwLock {
    const INIT: Self = Self(AtomicUsize::new(0));

    type SharedGuard = GuardSend;
    type ExclusiveGuard = GuardSend;

    fn lock_shared(&self) -> GuardSend {
        loop {
            if let Some(guard) = self.try_lock_shared() {
                return guard;
            }
            spin_loop();
        }
    }

    fn try_lock_shared(&self) -> Option<GuardSend> {
        let mut state = self.0.load(Ordering::Relaxed);
        while state & WRITER == 0 {
            let next = state.checked_add(READER).expect("too many shared locks");
            match self
                .0
                .compare_exchange_weak(state, next, Ordering::Acquire, Ordering::Relaxed)
            {
                Ok(_) => return Some(GuardSend::new()),
                Err(current) => state = current,
            }
        }
        None
    }

    unsafe fn unlock_shared(&self, _guard: GuardSend) {
        self.0.fetch_sub(READER, Ordering::Release);
    }

    fn lock_exclusive(&self) -> GuardSend {
        loop {
            if let Some(guard) = self.try_lock_exclusive() {
                return guard;
            }
            spin_loop();
        }
    }

    fn try_lock_exclusive(&self) -> Option<GuardSend> {
        self.0
            .compare_exchange(0, WRITER, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| GuardSend::new())
    }

    unsafe fn unlock_exclusive(&self, _guard: GuardSend) {
        self.0.store(0, Ordering::Release);
    }

    fn is_locked(&self) -> bool {
        self.0.load(Ordering::Relaxed) != 0
    }

    fn is_locked_exclusive(&self) -> bool {
        self.0.load(Ordering::Relaxed) & WRITER != 0
    }
}
