use crate::AudioState;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::engine::Validate;
use acacia_audio_core::{AudioBusId, AudioError, AudioVoiceId};
use acacia_audio_mixer::command::MixCommand;
use acacia_audio_mixer::mixer::topology::GraphLayout;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_mixer::{command::AudioCommand, schema::hdr::AudioHdrConfig};
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;
use acacia_audio_voice::voice::monitor::VoiceContribution;

impl AudioState {
    /// Give a bus an HDR window, or take it away with `None`. The window keeps
    /// the reduction it holds, so a change while sounds play does not click. A
    /// runtime update rebuilds the bus graph and clears every window.
    pub fn set_bus_hdr(&mut self, bus: AudioBusId, config: Option<AudioHdrConfig>) -> Result<(), AudioError> {
        if let Some(config) = &config {
            config.validate()?;
        }
        GraphLayout::with_config(self.runtime_config(), |layout| {
            layout
                .index(bus)
                .ok_or_else(|| AudioError::InvalidBus(bus.raw().to_string()))
        })?;
        self.send_control(AudioCommand::Mix(MixCommand::SetBusHdr { bus, config }))
    }
}

impl AudioState {
    /// Reopen the streams whose voices went virtual under Play from Beginning.
    /// A seek that cannot run now keeps its request for the next update.
    pub(crate) fn service_virtual_rewinds(&mut self) {
        loop {
            let requested = self
                .tracked_voices
                .iter()
                .find_map(|(id, tracked)| tracked.monitor.take_rewind().then_some(*id));
            let Some(voice) = requested else { return };
            if self.seek(voice, 0.0).is_err() {
                if let Some(tracked) = self.tracked_voices.get(&voice) {
                    tracked.monitor.request_rewind();
                }
                return;
            }
        }
    }

    /// What each live voice last put into the mix, in voice order.
    pub(crate) fn voice_contributions(&self) -> Vec<(AudioVoiceId, AudioBusId, VoiceContribution)> {
        let mut voices: Vec<_> = self
            .voice_pool
            .virtual_voices
            .iter()
            .filter_map(|voice| {
                let monitor = &self.tracked_voices.get(&voice.id)?.monitor;
                (!monitor.read().state.is_terminal()).then(|| (voice.id, voice.bus, monitor.contribution()))
            })
            .collect();
        voices.sort_by_key(|voice| voice.0);
        voices
    }
}
