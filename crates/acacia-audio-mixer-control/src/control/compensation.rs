use super::*;
use acacia_audio_mixer::mixer::compensation::LatencyCompensation;
use acacia_audio_mixer::mixer::compensation::LatencyCompensationInternal;
use acacia_audio_mixer::mixer::compensation::LatencyCompensationStatus;

impl<H: ControlHost> AudioMixer<H> {
    /// Align every audio route to this total DSP delay. Zero disables
    /// compensation. Device latency is separate. A chain exceeding the
    /// budget bypasses compensation and reports `BudgetExceeded`.
    /// Changing the budget, routing or effect latency clears affected delay
    /// history; configure before playback when uninterrupted audio is needed.
    pub fn set_latency_compensation(&mut self, frames: u32) -> Result<(), AudioError> {
        let compensation = if frames == 0 {
            None
        } else {
            Some(LatencyCompensation::new(
                frames,
                &self.resources.mix_layout,
                self.resources.limits.max_frames,
                self.resources.sample_rate,
                self.resources.physical_voices,
                &self.layout,
                &self.memory,
            )?)
        };
        let meter = compensation.as_ref().map(|c| Arc::clone(c.meter()));
        self.sender
            .send(AudioCommand::SetLatencyCompensation { compensation })?;
        self.compensation = meter;
        Ok(())
    }

    pub(crate) fn latency_compensation(&self) -> LatencyCompensationStatus {
        self.compensation
            .as_ref()
            .map_or_else(Default::default, |meter| meter.read())
    }
}

#[cfg(test)]
#[path = "../tests/control/compensation.rs"]
mod tests;
