//! Release queue shared between `AudioEvents` and script-owned
//! `AudioEventInstance` handles so `Drop` never needs `&mut ScriptCtx`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use acacia_audio_core::AudioEventId;

/// Thread-safe release queue owned by an [`AudioEvents`](super::AudioEvents)
/// resource and cloned into each script-owned handle.
///
/// The hot path (`pop` when empty) performs a single atomic load without
/// locking or allocating.
#[derive(Clone, Default)]
pub(crate) struct DroppedAudioEvents {
    has_dropped: Arc<AtomicBool>,
    queue: Arc<Mutex<Vec<AudioEventId>>>,
}

impl DroppedAudioEvents {
    #[cfg(feature = "native-scripts")]
    pub(crate) fn push(&self, id: AudioEventId) {
        let mut queue = self.queue.lock().unwrap_or_else(|poison| poison.into_inner());
        queue.push(id);
        self.has_dropped.store(true, Ordering::Release);
    }

    pub(crate) fn pop(&self) -> Option<AudioEventId> {
        if !self.has_dropped.load(Ordering::Acquire) {
            return None;
        }
        let mut queue = self.queue.lock().unwrap_or_else(|poison| poison.into_inner());
        let next = queue.pop();
        if queue.is_empty() {
            self.has_dropped.store(false, Ordering::Release);
        }
        next
    }
}
