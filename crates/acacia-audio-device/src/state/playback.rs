use super::AudioState;
use crate::state::source_tracking::AudioSourceTrackingInternal as _;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::AudioVoiceId;
#[cfg(feature = "convolution")]
use acacia_audio_core::engine::RawId as _;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitor;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;

impl AudioState {
    pub fn voice_monitor(&self, voice: AudioVoiceId) -> Option<AudioVoiceMonitor> {
        self.tracked_voices.get(&voice).map(|tracked| tracked.monitor.clone())
    }

    pub fn reconcile_voices(&mut self) {
        self.refresh_voice_concurrency();
        self.tracked_audio_sources.retain(|_, voices| {
            voices.retain(|id| {
                !self
                    .tracked_voices
                    .get(id)
                    .is_some_and(|tracked| tracked.monitor.read().state.is_terminal())
            });
            !voices.is_empty()
        });
        #[cfg(feature = "convolution")]
        self.pending_voice_impulses.retain(|(voice, _), _| {
            self.tracked_voices
                .get(&AudioVoiceId::from_raw(*voice))
                .is_some_and(|tracked| !tracked.monitor.read().state.is_terminal())
        });
        self.tracked_voices.retain(|id, tracked| {
            if tracked.monitor.read().state.is_terminal() {
                self.voice_pool.free(*id);
                false
            } else {
                true
            }
        });
    }

    pub(super) fn retire_monitors(&mut self) {
        for tracked in self.tracked_voices.values() {
            if !tracked.monitor.read().state.is_terminal() {
                tracked
                    .monitor
                    .update(AudioRenderState::Stopped, self.clock.current_samples());
            }
        }
        self.tracked_voices.clear();
        #[cfg(feature = "convolution")]
        self.pending_voice_impulses.clear();
    }
}

impl Drop for AudioState {
    fn drop(&mut self) {
        self.command_capture.retire();
        self.request_stop_all();
        self.retire_monitors();
    }
}
