//! What the preview holds and what the Clip Audition window reads, shared from
//! its thread with anything that wants to look.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use super::audition::{AuditionStatus, Engine};

/// What a preview holds right now. All of it but `auditions` returns to zero
/// when the preview ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PreviewCounters {
    /// Threads running an engine or waiting to. One after the first preview,
    /// until the session stops.
    pub workers: usize,
    pub engines: usize,
    pub voices: usize,
    pub devices: usize,
    pub loaded_clips: usize,
    pub resident_bytes: u64,
    /// Every audition that started, which only grows.
    pub auditions: u64,
}

impl PreviewCounters {
    /// Nothing is playing, loaded or open.
    pub fn is_idle(&self) -> bool {
        self.engines == 0
            && self.voices == 0
            && self.devices == 0
            && self.loaded_clips == 0
            && self.resident_bytes == 0
    }
}

#[derive(Default)]
pub struct SharedCounters {
    pub(super) workers: AtomicUsize,
    engines: AtomicUsize,
    voices: AtomicUsize,
    devices: AtomicUsize,
    loaded_clips: AtomicUsize,
    resident_bytes: AtomicU64,
    pub(super) auditions: AtomicU64,
    status: Mutex<AuditionStatus>,
    #[cfg(test)]
    changed: std::sync::Condvar,
    #[cfg(test)]
    revision: Mutex<u64>,
}

impl SharedCounters {
    #[cfg(test)]
    pub(super) fn notify_changed(&self) {
        *self.revision.lock().unwrap() += 1;
        self.changed.notify_all();
    }

    #[cfg(test)]
    pub(super) fn wait_until(
        &self,
        deadline: std::time::Instant,
        mut ready: impl FnMut() -> bool,
    ) -> bool {
        let mut revision = self.revision.lock().unwrap();
        while !ready() {
            let observed = *revision;
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return false;
            }
            revision = self
                .changed
                .wait_timeout_while(revision, remaining, |current| *current == observed)
                .unwrap()
                .0;
        }
        true
    }

    pub fn read(&self) -> PreviewCounters {
        PreviewCounters {
            workers: self.workers.load(Ordering::Acquire),
            engines: self.engines.load(Ordering::Acquire),
            voices: self.voices.load(Ordering::Acquire),
            devices: self.devices.load(Ordering::Acquire),
            loaded_clips: self.loaded_clips.load(Ordering::Acquire),
            resident_bytes: self.resident_bytes.load(Ordering::Acquire),
            auditions: self.auditions.load(Ordering::Acquire),
        }
    }

    /// The clip the preview has open and what it is doing with it.
    pub fn status(&self) -> AuditionStatus {
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(super) fn publish(&self, engine: Option<&Engine>, status: AuditionStatus) {
        let held = engine.map(Engine::holds).unwrap_or_default();
        self.engines
            .store(usize::from(engine.is_some()), Ordering::Release);
        self.voices.store(held.voices, Ordering::Release);
        self.devices.store(held.devices, Ordering::Release);
        self.loaded_clips
            .store(held.loaded_clips, Ordering::Release);
        self.resident_bytes
            .store(held.resident_bytes, Ordering::Release);
        *self.status.lock().unwrap_or_else(PoisonError::into_inner) = status;
        #[cfg(test)]
        self.notify_changed();
    }
}
