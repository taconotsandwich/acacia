use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::{
    Arc,
    atomic::{AtomicI32, Ordering},
};
#[cfg(not(target_arch = "wasm32"))]
use std::{sync::OnceLock, thread::Thread};

struct WakeState {
    sequence: AtomicI32,
    _reservation: acacia_audio_core::memory::MemoryReservation,
    #[cfg(not(target_arch = "wasm32"))]
    thread: OnceLock<Thread>,
    #[cfg(all(
        target_arch = "wasm32",
        not(all(feature = "web-worklet", target_feature = "atomics"))
    ))]
    web_worker: std::sync::atomic::AtomicU64,
}
#[derive(Clone)]
pub(crate) struct WeakRenderWake(std::sync::Weak<WakeState>);

impl WeakRenderWake {
    pub(crate) fn notify(&self) {
        if let Some(state) = self.0.upgrade() {
            RenderWake(state).notify();
        }
    }
}

impl std::task::Wake for WeakRenderWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.notify();
    }
}

#[derive(Clone)]
pub(in crate::output) struct RenderWake(Arc<WakeState>);

impl RenderWake {
    pub(in crate::output) fn new(
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let reservation = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Streams,
            acacia_audio_core::memory::arc_storage_bytes::<WakeState>() as u64,
        )?;
        Ok(Self(Arc::new(WakeState {
            sequence: AtomicI32::new(0),
            #[cfg(not(target_arch = "wasm32"))]
            thread: OnceLock::new(),
            #[cfg(all(
                target_arch = "wasm32",
                not(all(feature = "web-worklet", target_feature = "atomics"))
            ))]
            web_worker: std::sync::atomic::AtomicU64::new(0),
            _reservation: reservation,
        })))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::output) fn register(&self) {
        self.0
            .thread
            .set(std::thread::current())
            .expect("audio producer thread registered once");
    }

    #[cfg(any(
        not(target_arch = "wasm32"),
        all(feature = "web-worklet", target_feature = "atomics")
    ))]
    pub(in crate::output) fn snapshot(&self) -> i32 {
        self.0.sequence.load(Ordering::Acquire)
    }

    pub(crate) fn downgrade(&self) -> WeakRenderWake {
        WeakRenderWake(Arc::downgrade(&self.0))
    }

    pub(in crate::output) fn waker(&self) -> std::task::Waker {
        std::task::Waker::from(Arc::new(self.downgrade()))
    }

    #[cfg(all(
        target_arch = "wasm32",
        not(all(feature = "web-worklet", target_feature = "atomics"))
    ))]
    pub(in crate::output) fn set_web_worker(&self, id: u64) {
        self.0.web_worker.store(id, Ordering::Release);
    }

    pub(in crate::output) fn notify(&self) {
        self.0.sequence.fetch_add(1, Ordering::Release);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(thread) = self.0.thread.get() {
            thread.unpark();
        }
        #[cfg(all(target_arch = "wasm32", feature = "web-worklet", target_feature = "atomics"))]
        // SAFETY: the Arc retains this aligned atomic in shared WASM memory.
        // Notification does not wait or allocate on the audio callback thread.
        unsafe {
            core::arch::wasm32::memory_atomic_notify(self.0.sequence.as_ptr(), 1);
        }
        #[cfg(all(
            target_arch = "wasm32",
            not(all(feature = "web-worklet", target_feature = "atomics"))
        ))]
        {
            let id = self.0.web_worker.load(Ordering::Acquire);
            if id != 0 {
                super::notify_web_worker(id);
            }
        }
    }

    #[cfg(any(
        not(target_arch = "wasm32"),
        all(feature = "web-worklet", target_feature = "atomics")
    ))]
    pub(in crate::output) fn wait(&self, observed: i32, timeout: std::time::Duration) {
        self.wait_until_notified(observed, Some(timeout));
    }

    #[cfg(any(
        not(target_arch = "wasm32"),
        all(feature = "web-worklet", target_feature = "atomics")
    ))]
    pub(in crate::output) fn wait_indefinitely(&self, observed: i32) {
        self.wait_until_notified(observed, None);
    }

    #[cfg(any(
        not(target_arch = "wasm32"),
        all(feature = "web-worklet", target_feature = "atomics")
    ))]
    fn wait_until_notified(&self, observed: i32, timeout: Option<std::time::Duration>) {
        #[cfg(not(target_arch = "wasm32"))]
        match timeout {
            Some(timeout) => {
                if self.snapshot() == observed {
                    std::thread::park_timeout(timeout);
                }
            }
            None => {
                while self.snapshot() == observed {
                    std::thread::park();
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "web-worklet", target_feature = "atomics"))]
        // SAFETY: only the producer worker waits. The Arc keeps the aligned
        // atomic alive, and the expected value prevents losing an earlier wake.
        unsafe {
            match timeout {
                Some(duration) => {
                    let timeout_ns = duration.as_nanos().min(i64::MAX as u128) as i64;
                    core::arch::wasm32::memory_atomic_wait32(self.0.sequence.as_ptr(), observed, timeout_ns);
                }
                None => {
                    while self.snapshot() == observed {
                        core::arch::wasm32::memory_atomic_wait32(self.0.sequence.as_ptr(), observed, -1);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/output/worker/wake.rs"]
pub(crate) mod tests;
