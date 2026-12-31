use super::*;
use acacia_audio_analysis::{AudioOnsetEvent, AudioOnsetOptions, AudioOnsetSnapshot, OnsetAnalyzer};

const SLOT: usize = 5 + acacia_audio_pcm::MAX_SUBSCRIPTIONS;

impl<H: ControlHost> AudioMixer<H> {
    /// Analyze post-fader audio downmixed to mono, with a bounded queue of detected attacks.
    pub fn start_onset(&mut self, bus: AudioBusId, options: &AudioOnsetOptions) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        let analyzer = OnsetAnalyzer::new(options, self.resources.sample_rate, Some(&self.memory))?;
        let shared = analyzer.shared();
        self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: SLOT,
            analyzer: Some(Box::new(analyzer)),
        })?;
        self.buses[index].onset = Some(shared);
        Ok(())
    }

    pub fn stop_onset(&mut self, bus: AudioBusId) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        if self.buses[index].onset.is_none() {
            return Ok(());
        }
        self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: SLOT,
            analyzer: None,
        })?;
        self.buses[index].onset = None;
        Ok(())
    }

    pub fn reset_onset(&self, bus: AudioBusId) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        if let Some(shared) = &self.buses[index].onset {
            shared.request_reset();
        }
        Ok(())
    }

    pub fn onset_running(&self, bus: AudioBusId) -> bool {
        self.bus(bus).is_some_and(|info| info.onset.is_some())
    }

    pub fn onset(&self, bus: AudioBusId) -> Option<AudioOnsetSnapshot> {
        self.bus(bus)
            .and_then(|info| info.onset.as_ref())
            .and_then(|shared| shared.read())
    }

    /// Consume the oldest queued onset. Multiple readers share this queue.
    pub fn poll_onset(&self, bus: AudioBusId) -> Option<AudioOnsetEvent> {
        self.bus(bus)
            .and_then(|info| info.onset.as_ref())
            .and_then(|shared| shared.poll())
    }
}

#[cfg(test)]
#[path = "../tests/control/onset_memory.rs"]
mod memory_tests;

#[cfg(test)]
#[path = "../tests/control/onset.rs"]
mod tests;
