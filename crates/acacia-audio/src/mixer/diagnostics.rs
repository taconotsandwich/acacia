use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct AudioDiagnostics {
    inner: Arc<AudioDiagnosticsInner>,
}

#[derive(Debug, Default)]
struct AudioDiagnosticsInner {
    voices_rejected: AtomicU64,
    scheduled_rejected: AtomicU64,
    commands_dropped: AtomicU64,
    callback_overruns: AtomicU64,
    stream_starvations: AtomicU64,
    stream_underrun_frames: AtomicU64,
    reclaim_overflow: AtomicU64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioDiagnosticsSnapshot {
    pub voices_rejected: u64,
    pub scheduled_rejected: u64,
    pub commands_dropped: u64,
    /// Device deadlines missed by callback execution or unavailable prepared PCM.
    pub callback_overruns: u64,
    pub stream_starvations: u64,
    pub stream_underrun_frames: u64,
    pub reclaim_overflow: u64,
}

impl AudioDiagnostics {
    pub fn snapshot(&self) -> AudioDiagnosticsSnapshot {
        AudioDiagnosticsSnapshot {
            voices_rejected: self.inner.voices_rejected.load(Ordering::Relaxed),
            scheduled_rejected: self.inner.scheduled_rejected.load(Ordering::Relaxed),
            commands_dropped: self.inner.commands_dropped.load(Ordering::Relaxed),
            callback_overruns: self.inner.callback_overruns.load(Ordering::Relaxed),
            stream_starvations: self.inner.stream_starvations.load(Ordering::Relaxed),
            stream_underrun_frames: self.inner.stream_underrun_frames.load(Ordering::Relaxed),
            reclaim_overflow: self.inner.reclaim_overflow.load(Ordering::Relaxed),
        }
    }

    pub(crate) fn reject_voice(&self) {
        self.inner.voices_rejected.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn reject_scheduled(&self) {
        self.inner
            .scheduled_rejected
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn drop_command(&self) {
        self.inner.commands_dropped.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_callback_overrun(&self) {
        self.inner.callback_overruns.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_stream_underrun(&self, frames: u64) {
        if frames == 0 {
            return;
        }
        self.inner
            .stream_starvations
            .fetch_add(1, Ordering::Relaxed);
        self.inner
            .stream_underrun_frames
            .fetch_add(frames, Ordering::Relaxed);
    }

    pub(crate) fn record_reclaim_overflow(&self) {
        self.inner.reclaim_overflow.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_reports_each_counter() {
        let diagnostics = AudioDiagnostics::default();
        diagnostics.reject_voice();
        diagnostics.reject_scheduled();
        diagnostics.drop_command();
        diagnostics.record_callback_overrun();
        diagnostics.record_stream_underrun(7);
        diagnostics.record_reclaim_overflow();

        assert_eq!(
            diagnostics.snapshot(),
            AudioDiagnosticsSnapshot {
                voices_rejected: 1,
                scheduled_rejected: 1,
                commands_dropped: 1,
                callback_overruns: 1,
                stream_starvations: 1,
                stream_underrun_frames: 7,
                reclaim_overflow: 1,
            }
        );
    }
}
