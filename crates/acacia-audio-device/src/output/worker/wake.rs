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
}
test_access! {

#[derive(Clone)]
pub(in crate::output) struct RenderWake(Arc<WakeState>);
}

impl RenderWake {
    test_access! {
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
                _reservation: reservation,
            })))
        }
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

    pub(in crate::output) fn notify(&self) {
        self.0.sequence.fetch_add(1, Ordering::Release);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(thread) = self.0.thread.get() {
            thread.unpark();
        }
        #[cfg(all(
            target_arch = "wasm32",
            feature = "web-worklet",
            target_feature = "atomics"
        ))]
        // SAFETY: the Arc retains this aligned atomic in shared WASM memory.
        // Notification does not wait or allocate on the audio callback thread.
        unsafe {
            core::arch::wasm32::memory_atomic_notify(self.0.sequence.as_ptr(), 1);
        }
    }

    #[cfg(any(
        not(target_arch = "wasm32"),
        all(feature = "web-worklet", target_feature = "atomics")
    ))]
    pub(in crate::output) fn wait(&self, observed: i32, timeout: std::time::Duration) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.snapshot() == observed {
            std::thread::park_timeout(timeout);
        }
        #[cfg(all(
            target_arch = "wasm32",
            feature = "web-worklet",
            target_feature = "atomics"
        ))]
        // SAFETY: only the producer worker waits. The Arc keeps the aligned
        // atomic alive, and the expected value prevents losing an earlier wake.
        unsafe {
            core::arch::wasm32::memory_atomic_wait32(
                self.0.sequence.as_ptr(),
                observed,
                timeout.as_nanos().min(i64::MAX as u128) as i64,
            );
        }
    }
}

#[cfg(test)]
#[path = "../../tests/output/worker/wake.rs"]
pub(crate) mod tests;
