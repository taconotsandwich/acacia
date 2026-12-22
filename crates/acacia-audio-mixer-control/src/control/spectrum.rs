use super::*;
use acacia_audio_analysis::{AudioSpectrumOptions, AudioSpectrumSnapshot, SpectrumAnalyzer};

/// The analyzer slot the spectrum tap takes on every bus.
const SPECTRUM_SLOT: usize = 0;

impl<H: ControlHost> AudioMixer<H> {
    /// Start analyzing the bus's post-fader output; a tap already running
    /// on the bus is replaced. The first snapshot arrives once a whole hop
    /// has been rendered.
    pub fn start_spectrum(&mut self, bus: AudioBusId, options: &AudioSpectrumOptions) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        let analyzer = SpectrumAnalyzer::new(options, self.resources.sample_rate, Some(&self.memory))?;
        let shared = analyzer.shared();
        self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: SPECTRUM_SLOT,
            analyzer: Some(Box::new(analyzer)),
        })?;
        self.buses[index].spectrum = Some(shared);
        Ok(())
    }

    /// Stop the bus's spectrum tap. A bus without one is left alone.
    pub fn stop_spectrum(&mut self, bus: AudioBusId) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        if self.buses[index].spectrum.is_none() {
            return Ok(());
        }
        self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: SPECTRUM_SLOT,
            analyzer: None,
        })?;
        self.buses[index].spectrum = None;
        Ok(())
    }

    /// Whether a spectrum tap runs on the bus.
    pub fn spectrum_running(&self, bus: AudioBusId) -> bool {
        self.bus(bus).is_some_and(|info| info.spectrum.is_some())
    }

    /// The newest analysis of the bus, or `None` while no tap runs or none
    /// has completed a hop yet. This allocates the bins; `read_spectrum`
    /// fills a snapshot the caller keeps.
    pub fn spectrum(&self, bus: AudioBusId) -> Option<AudioSpectrumSnapshot> {
        let mut snapshot = AudioSpectrumSnapshot::default();
        self.read_spectrum(bus, &mut snapshot).then_some(snapshot)
    }

    /// Fill `snapshot` with the newest analysis of the bus, without
    /// allocating when the snapshot was sized by an earlier read. False
    /// means no new reading: no tap runs, none has completed a hop yet, or
    /// the render thread kept overtaking the read.
    pub fn read_spectrum(&self, bus: AudioBusId, snapshot: &mut AudioSpectrumSnapshot) -> bool {
        self.bus(bus)
            .and_then(|info| info.spectrum.as_ref())
            .is_some_and(|shared| shared.read_into(snapshot))
    }
}

#[cfg(test)]
#[path = "../tests/control/spectrum.rs"]
pub(crate) mod tests;
