use crate::AudioState;
use crate::state::AudioStateInternal as _;
use acacia_audio_core::{AudioError, BusId, VoiceId};
use acacia_audio_mixer::command::MixCommand;
use acacia_audio_mixer::mixer::topology::GraphLayout;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_mixer::voice::monitor::VoiceContribution;
use acacia_audio_mixer::voice::monitor::VoiceMonitorInternal;
use acacia_audio_mixer::{command::AudioCommand, schema::hdr::HdrConfig};

impl AudioState {
    /// Give a bus an HDR window, or take it away with `None`. The window keeps
    /// the reduction it holds, so a change while sounds play does not click. A
    /// runtime update rebuilds the bus graph and clears every window.
    pub fn set_bus_hdr(&mut self, bus: BusId, config: Option<HdrConfig>) -> Result<(), AudioError> {
        if let Some(config) = &config {
            config.validate()?;
        }
        GraphLayout::with_config(self.runtime_config(), |layout| {
            layout
                .index(bus)
                .ok_or_else(|| AudioError::InvalidBus(bus.0.to_string()))
        })?;
        self.send_control(AudioCommand::Mix(MixCommand::SetBusHdr { bus, config }))
    }
}

pub trait AudioStateInternal: Sized {
    /// Reopen the streams whose voices went virtual under Play from Beginning.
    /// A seek that cannot run now keeps its request for the next update.
    fn service_virtual_rewinds(&mut self);

    /// What each live voice last put into the mix, in voice order.
    fn voice_contributions(&self) -> Vec<(VoiceId, BusId, VoiceContribution)>;
}

impl AudioStateInternal for AudioState {
    /// Reopen the streams whose voices went virtual under Play from Beginning.
    /// A seek that cannot run now keeps its request for the next update.
    fn service_virtual_rewinds(&mut self) {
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
    fn voice_contributions(&self) -> Vec<(VoiceId, BusId, VoiceContribution)> {
        let mut voices: Vec<_> = self
            .voice_pool
            .virtual_voices
            .iter()
            .filter_map(|voice| {
                let monitor = &self.tracked_voices.get(&voice.id)?.monitor;
                (!monitor.read().state.is_terminal())
                    .then(|| (voice.id, voice.bus, monitor.contribution()))
            })
            .collect();
        voices.sort_by_key(|voice| voice.0);
        voices
    }
}
