use super::*;
use acacia_audio_analysis::{AudioLoudnessHistogram, AudioLoudnessSnapshot, LoudnessAnalyzer};

/// The analyzer slot the loudness tap takes on every bus.
const LOUDNESS_SLOT: usize = 1;

impl<H: ControlHost> AudioMixer<H> {
    /// Start measuring the bus's post-fader loudness and true peak; a tap
    /// already running on the bus starts over. The first reading arrives
    /// after 100 ms of audio, the momentary loudness after 400 ms and the
    /// short-term loudness after 3 s.
    pub fn start_loudness(&mut self, bus: AudioBusId) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        let analyzer = LoudnessAnalyzer::new(
            self.resources.sample_rate,
            &self.resources.mix_layout,
            Some(&self.memory),
        )?;
        let shared = analyzer.shared();
        self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: LOUDNESS_SLOT,
            analyzer: Some(Box::new(analyzer)),
        })?;
        self.buses[index].loudness = Some(shared);
        Ok(())
    }

    /// Stop the bus's loudness tap. A bus without one is left alone.
    pub fn stop_loudness(&mut self, bus: AudioBusId) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        if self.buses[index].loudness.is_none() {
            return Ok(());
        }
        self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: LOUDNESS_SLOT,
            analyzer: None,
        })?;
        self.buses[index].loudness = None;
        Ok(())
    }

    /// Whether a loudness tap runs on the bus.
    pub fn loudness_running(&self, bus: AudioBusId) -> bool {
        self.bus(bus).is_some_and(|info| info.loudness.is_some())
    }

    /// Start the bus's measurement over: the integrated loudness, the
    /// maxima and the true peak forget what they heard. A bus without a
    /// tap is left alone.
    pub fn reset_loudness(&self, bus: AudioBusId) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        if let Some(shared) = &self.buses[index].loudness {
            shared.request_reset();
        }
        Ok(())
    }

    /// The newest reading of the bus, or `None` while no tap runs or none
    /// has completed a block yet.
    pub fn loudness(&self, bus: AudioBusId) -> Option<AudioLoudnessSnapshot> {
        self.bus(bus)
            .and_then(|info| info.loudness.as_ref())
            .and_then(|shared| shared.read())
    }

    pub fn loudness_histogram(&self, bus: AudioBusId) -> Option<AudioLoudnessHistogram> {
        let mut histogram = AudioLoudnessHistogram::default();
        self.read_loudness_histogram(bus, &mut histogram).then_some(histogram)
    }

    /// Reuse the histogram buffer, with a snapshot from the same publication.
    pub fn read_loudness_histogram(&self, bus: AudioBusId, histogram: &mut AudioLoudnessHistogram) -> bool {
        self.bus(bus)
            .and_then(|info| info.loudness.as_ref())
            .is_some_and(|shared| shared.read_histogram(histogram))
    }
}

#[cfg(test)]
#[path = "../tests/control/loudness.rs"]
pub(crate) mod tests;
