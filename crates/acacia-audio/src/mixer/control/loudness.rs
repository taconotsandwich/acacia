use super::*;
use crate::analysis::{LoudnessAnalyzer, LoudnessSnapshot};

/// The analyzer slot the loudness tap takes on every bus.
const LOUDNESS_SLOT: usize = 1;

impl AudioMixer {
    /// Start measuring the bus's post-fader loudness and true peak; a tap
    /// already running on the bus starts over. The first reading arrives
    /// after 100 ms of audio, the momentary loudness after 400 ms and the
    /// short-term loudness after 3 s.
    pub fn start_loudness(&mut self, bus: BusId) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        let analyzer = LoudnessAnalyzer::new(self.resources.sample_rate);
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
    pub fn stop_loudness(&mut self, bus: BusId) -> Result<(), AudioError> {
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
    pub fn loudness_running(&self, bus: BusId) -> bool {
        self.bus(bus).is_some_and(|info| info.loudness.is_some())
    }

    /// Start the bus's measurement over: the integrated loudness, the
    /// maxima and the true peak forget what they heard. A bus without a
    /// tap is left alone.
    pub fn reset_loudness(&self, bus: BusId) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        if let Some(shared) = &self.buses[index].loudness {
            shared.request_reset();
        }
        Ok(())
    }

    /// The newest reading of the bus, or `None` while no tap runs or none
    /// has completed a block yet.
    pub fn loudness(&self, bus: BusId) -> Option<LoudnessSnapshot> {
        self.bus(bus)
            .and_then(|info| info.loudness.as_ref())
            .and_then(|shared| shared.read())
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/loudness.rs"]
mod tests;
