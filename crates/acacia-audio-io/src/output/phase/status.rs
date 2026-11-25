use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use block2::RcBlock;

use acacia_audio_core::memory::{AudioMemoryInternal, MemoryReservation};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

pub(super) struct Status {
    pub(super) live: AtomicBool,
    pub(super) prepared: AtomicI32,
    pub(super) failed: AtomicI32,
    wake_failure: Box<dyn Fn() + Send + Sync>,
    _reservation: MemoryReservation,
}

impl Status {
    test_access! {
        pub(super) fn new<F>(wake_failure: F, memory: &AudioMemory) -> Result<Arc<Self>, AudioError>
        where
            F: Fn() + Send + Sync + 'static,
        {
            let reservation = memory.reserve(
                AudioMemoryCategory::Streams,
                (acacia_audio_core::memory::arc_storage_bytes::<Self>() + std::mem::size_of::<F>())
                    as u64,
            )?;
            Ok(Arc::new(Self {
                live: AtomicBool::new(true),
                prepared: AtomicI32::new(-1),
                failed: AtomicI32::new(0),
                wake_failure: Box::new(wake_failure),
                _reservation: reservation,
            }))
        }
    }

    pub(super) fn fail(&self, reason: i32) {
        if self.live.load(Ordering::Acquire)
            && self
                .failed
                .compare_exchange(0, reason, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            (self.wake_failure)();
        }
    }
}

pub(super) struct Notifications {
    pub(super) prepared: RcBlock<dyn Fn(isize)>,
    pub(super) completed: RcBlock<dyn Fn(isize)>,
}

impl Notifications {
    test_access! {
        pub(super) fn new(status: &Arc<Status>, memory: &AudioMemory) -> Result<Self, AudioError> {
            let prepared_status = status.clone();
            let prepared = super::storage::block(memory, |reservation| {
                move |reason: isize| {
                    let _reservation = &reservation;
                    prepared_status
                        .prepared
                        .store(reason as i32, Ordering::Release);
                    if reason != 1 {
                        prepared_status.fail(1);
                    }
                }
            })?;
            let completion_status = status.clone();
            let completed = super::storage::block(memory, |reservation| {
                move |_: isize| {
                    let _reservation = &reservation;
                    // A pull stream is indefinite. Unsolicited completion means that
                    // the live output no longer consumes the mixer.
                    completion_status.fail(2);
                }
            })?;
            Ok(Self {
                prepared,
                completed,
            })
        }
    }
}

#[cfg(test)]
#[path = "../../tests/output/phase/status.rs"]
pub(crate) mod tests;
