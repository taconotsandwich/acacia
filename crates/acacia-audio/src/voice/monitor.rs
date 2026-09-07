use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PlaybackState {
    Pending,
    Scheduled,
    Playing,
    Paused,
    Stopping,
    Finished,
    Stopped,
    Rejected,
    Evicted,
}

impl PlaybackState {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Finished | Self::Stopped | Self::Rejected | Self::Evicted
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceStatus {
    pub state: PlaybackState,
    pub dsp_sample: u64,
}

#[derive(Clone)]
pub struct VoiceMonitor(Arc<AtomicU64>);

impl Default for VoiceMonitor {
    fn default() -> Self {
        Self(Arc::new(AtomicU64::new(0)))
    }
}

impl std::fmt::Debug for VoiceMonitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.read().fmt(f)
    }
}

impl PartialEq for VoiceMonitor {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl VoiceMonitor {
    pub fn read(&self) -> VoiceStatus {
        let packed = self.0.load(Ordering::Acquire);
        let state = match packed & 15 {
            0 => PlaybackState::Pending,
            1 => PlaybackState::Scheduled,
            2 => PlaybackState::Playing,
            3 => PlaybackState::Paused,
            4 => PlaybackState::Stopping,
            5 => PlaybackState::Finished,
            6 => PlaybackState::Stopped,
            7 => PlaybackState::Rejected,
            _ => PlaybackState::Evicted,
        };
        VoiceStatus {
            state,
            dsp_sample: packed >> 4,
        }
    }

    pub(crate) fn update(&self, state: PlaybackState, sample: u64) {
        let next = (sample.min(u64::MAX >> 4) << 4) | state as u64;
        let mut current = self.0.load(Ordering::Acquire);
        loop {
            let old_state = current & 15;
            if old_state >= PlaybackState::Finished as u64 || old_state == state as u64 {
                return;
            }
            match self
                .0
                .compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return,
                Err(observed) => current = observed,
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/voice/monitor.rs"]
mod tests;
