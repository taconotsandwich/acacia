use super::AudioState;
use crate::{PlaybackState, VoiceId, VoiceMonitor};

impl AudioState {
    pub fn voice_monitor(&self, voice: VoiceId) -> Option<VoiceMonitor> {
        self.monitors.get(&voice).cloned()
    }

    pub fn reconcile_voices(&mut self) {
        self.tracked_audio_sources.retain(|_, voices| {
            voices.retain(|id| {
                !self
                    .monitors
                    .get(id)
                    .is_some_and(|monitor| monitor.read().state.is_terminal())
            });
            !voices.is_empty()
        });
        self.monitors.retain(|id, monitor| {
            if monitor.read().state.is_terminal() {
                self.voice_pool.free(*id);
                false
            } else {
                true
            }
        });
    }

    pub(super) fn retire_monitors(&mut self) {
        for monitor in self.monitors.values() {
            if !monitor.read().state.is_terminal() {
                monitor.update(PlaybackState::Stopped, self.clock.current_samples());
            }
        }
        self.monitors.clear();
    }
}

impl Drop for AudioState {
    fn drop(&mut self) {
        self.request_stop_all();
        self.retire_monitors();
    }
}
