use super::*;
use acacia_audio_analysis::{AudioConstantQOptions, AudioConstantQSnapshot, ConstantQAnalyzer};

const SLOT: usize = 3 + acacia_audio_pcm::MAX_SUBSCRIPTIONS;

impl<H: ControlHost> AudioMixer<H> {
    /// Start post-fader constant-Q analysis, replacing the bus's previous tap.
    /// All kernels are prepared before the render command is sent.
    pub fn start_constant_q(&mut self, bus: AudioBusId, options: &AudioConstantQOptions) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        let analyzer = ConstantQAnalyzer::new(options, self.resources.sample_rate, Some(&self.memory))?;
        let shared = analyzer.shared();
        self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: SLOT,
            analyzer: Some(Box::new(analyzer)),
        })?;
        self.buses[index].constant_q = Some(shared);
        Ok(())
    }

    pub fn stop_constant_q(&mut self, bus: AudioBusId) -> Result<(), AudioError> {
        let index = self.bus_index(bus)?;
        if self.buses[index].constant_q.is_none() {
            return Ok(());
        }
        self.sender.send(AudioCommand::SetBusAnalyzer {
            bus,
            slot: SLOT,
            analyzer: None,
        })?;
        self.buses[index].constant_q = None;
        Ok(())
    }

    pub fn constant_q_running(&self, bus: AudioBusId) -> bool {
        self.bus(bus).is_some_and(|info| info.constant_q.is_some())
    }

    pub fn constant_q(&self, bus: AudioBusId) -> Option<AudioConstantQSnapshot> {
        let mut snapshot = AudioConstantQSnapshot::default();
        self.read_constant_q(bus, &mut snapshot).then_some(snapshot)
    }

    /// Reuse snapshot buffers without allocation once sized by the first read.
    pub fn read_constant_q(&self, bus: AudioBusId, snapshot: &mut AudioConstantQSnapshot) -> bool {
        self.bus(bus)
            .and_then(|info| info.constant_q.as_ref())
            .is_some_and(|shared| shared.read_into(snapshot))
    }
}

#[cfg(test)]
#[path = "../tests/control/constant_q.rs"]
mod tests;
