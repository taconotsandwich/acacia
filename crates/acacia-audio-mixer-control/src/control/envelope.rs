use super::*;
use acacia_audio_analysis::{AudioEnvelopeOptions, AudioEnvelopeSnapshot, EnvelopeAnalyzer};

const SLOT: usize = 4 + acacia_audio_pcm::MAX_SUBSCRIPTIONS;

impl<H: ControlHost> AudioMixer<H> {
    pub fn start_envelope(&mut self, bus: AudioBusId, options: &AudioEnvelopeOptions) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        let analyzer = EnvelopeAnalyzer::new(options, self.resources.sample_rate, Some(&self.memory))?;
        let shared = analyzer.shared();
        self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: SLOT,
            analyzer: Some(Box::new(analyzer)),
        })?;
        self.buses[index].envelope = Some(shared);
        Ok(())
    }

    pub fn stop_envelope(&mut self, bus: AudioBusId) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        if self.buses[index].envelope.is_none() {
            return Ok(());
        }
        self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: SLOT,
            analyzer: None,
        })?;
        self.buses[index].envelope = None;
        Ok(())
    }

    pub fn reset_envelope(&self, bus: AudioBusId) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        if let Some(shared) = &self.buses[index].envelope {
            shared.request_reset();
        }
        Ok(())
    }

    pub fn envelope_running(&self, bus: AudioBusId) -> bool {
        self.bus(bus).is_some_and(|info| info.envelope.is_some())
    }

    pub fn envelope(&self, bus: AudioBusId) -> Option<AudioEnvelopeSnapshot> {
        self.bus(bus)
            .and_then(|info| info.envelope.as_ref())
            .and_then(|shared| shared.read())
    }
}

#[cfg(test)]
#[path = "../tests/control/envelope.rs"]
mod tests;
